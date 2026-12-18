use super::{BrowserChatEffect, BrowserChatSession};
use conduit_core::{BootId, HostId};

fn session() -> BrowserChatSession {
    BrowserChatSession::prepare(
        "ws://127.0.0.1:4178",
        HostId::from("browser/test-host"),
        BootId::from("browser/test-boot"),
    )
    .unwrap()
}

fn connect(
    session: &mut BrowserChatSession,
) -> (conduit_face::Face, crate::workspace_mask::BrowserMaskEffect) {
    session
        .complete_simple(BrowserChatEffect::SocketOpen)
        .unwrap();
    let mut face: Option<conduit_face::Face> = None;
    let mut show = None;
    while session.effect() == BrowserChatEffect::Present {
        face = Some(serde_json::from_slice(session.effect_bytes()).unwrap());
        session.complete_simple(BrowserChatEffect::Present).unwrap();
        show = Some(serde_json::from_slice(session.interaction_text()).unwrap());
    }
    assert_eq!(session.effect(), BrowserChatEffect::SocketReceive);
    (face.unwrap(), show.unwrap())
}

fn interaction_frame(
    face: &conduit_face::Face,
    show: &crate::workspace_mask::BrowserMaskEffect,
    value: &str,
    sequence: u64,
) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "face_id": face.identity.as_str(),
        "face_revision": face.revision,
        "show_id": show.show_id,
        "action_id": conduit_chat::CHAT_SEND_ACTION,
        "target": conduit_chat::CHAT_MESSAGE_TARGET,
        "arguments": [{
            "name": conduit_chat::CHAT_MESSAGE_INPUT,
            "value_kind": conduit_face::UTF8_TEXT_VALUE_KIND,
            "value": value.as_bytes(),
        }],
        "sequence": sequence,
    }))
    .unwrap()
}

#[test]
fn browser_chat_runs_planned_kernel_effects_with_preemption_and_disconnect() {
    let mut session = session();
    assert_eq!(session.effect(), BrowserChatEffect::SocketOpen);
    let (face, show) = connect(&mut session);

    let frame = interaction_frame(&face, &show, "hello from A", 0);
    session.submit(&frame).unwrap();
    while session.effect() == BrowserChatEffect::Present {
        session.complete_simple(BrowserChatEffect::Present).unwrap();
    }
    assert_eq!(session.effect(), BrowserChatEffect::SocketSend);
    assert_eq!(session.effect_bytes(), b"hello from A");
    session
        .complete_simple(BrowserChatEffect::SocketSend)
        .unwrap();
    assert_eq!(session.effect(), BrowserChatEffect::SocketReceive);

    session.receive(b"hello from A").unwrap();
    assert_eq!(session.effect(), BrowserChatEffect::Present);
    assert!(session
        .effect_bytes()
        .windows(12)
        .any(|bytes| bytes == b"hello from A"));
    session.complete_simple(BrowserChatEffect::Present).unwrap();
    assert_eq!(session.effect(), BrowserChatEffect::SocketReceive);
    assert!(session.capacity_stable());
    assert!(!session
        .identity_text()
        .windows(5)
        .any(|item| item == b"hello"));

    session.disconnect().unwrap();
    while matches!(
        session.effect(),
        BrowserChatEffect::Present | BrowserChatEffect::SocketClose
    ) {
        let effect = session.effect();
        session.complete_simple(effect).unwrap();
    }
    assert_eq!(session.status(), 1);
    assert!(session.disconnected());
    assert!(session.request_count() >= 5);
    assert!(session.capacity_stable());
}

#[test]
fn malformed_and_oversize_browser_messages_fail_before_kernel_admission() {
    let mut session = session();
    let _ = connect(&mut session);
    assert!(session.submit(&[]).is_err());
    assert!(session
        .receive(&vec![
            0;
            conduit_net::MAXIMUM_EXTERNAL_WEBSOCKET_MESSAGE_BYTES
                as usize
                + 1
        ])
        .is_err());
    assert_eq!(session.effect(), BrowserChatEffect::SocketReceive);
}

#[test]
fn configured_host_and_boot_are_canonical_runtime_identity() {
    let session = BrowserChatSession::prepare(
        "ws://127.0.0.1:4178",
        HostId::from("browser/independent-tab"),
        BootId::from("browser/fresh-boot"),
    )
    .unwrap();
    let identity = std::str::from_utf8(session.identity_text()).unwrap();
    assert!(identity.contains("host=browser/independent-tab"));
    assert!(identity.contains("boot=browser/fresh-boot"));
}

#[test]
fn chat_submission_uses_only_the_matching_admitted_mask_interaction() {
    use conduit_chat::ChatSubmissionRefusal;
    use conduit_face::FaceInteractionDisposition;
    fn submit_to_mask(chat: &mut BrowserChatSession, value: &str) -> conduit_face::FaceInteraction {
        let (face, show) = connect(chat);
        let proposed = serde_json::from_slice(&interaction_frame(&face, &show, value, 0)).unwrap();
        chat.mask
            .as_mut()
            .unwrap()
            .interact(&proposed)
            .unwrap()
            .correlation
            .interaction
    }
    let mut chat = session();
    let interaction = submit_to_mask(&mut chat, "Résumé");
    let bytes = interaction.encode();
    let other = submit_to_mask(&mut session(), "A different valid submission").encode();
    let ledger = &mut chat.interaction_ledger;
    assert_eq!(
        chat.chat_state.submitted_message(&bytes, ledger),
        Err(ChatSubmissionRefusal::NoAdmittedInteraction)
    );
    ledger.admit(interaction).unwrap();
    let mut trailing = bytes.clone();
    trailing.push(0);
    for mismatch in [&other[..], &trailing, &bytes[..bytes.len() - 1]] {
        assert_eq!(
            chat.chat_state.submitted_message(mismatch, ledger),
            Err(ChatSubmissionRefusal::DifferentAdmittedInteraction)
        );
    }
    assert_eq!(
        chat.chat_state.submitted_message(&bytes, ledger),
        Ok("Résumé")
    );
    ledger
        .finish_front(FaceInteractionDisposition::Accepted {
            operation_request_id: "test/accepted".into(),
        })
        .unwrap();
    assert_eq!(
        chat.chat_state.submitted_message(&bytes, ledger),
        Err(ChatSubmissionRefusal::NoAdmittedInteraction)
    );
}

#[test]
fn refused_chat_fore_leaves_no_interaction_admitted() {
    let mut chat = session();
    let (face, show) = connect(&mut chat);
    assert!(chat
        .submit(&interaction_frame(&face, &show, "Not delivered", 1))
        .is_err());
    assert!(chat.interaction_ledger.front().is_none());
}
