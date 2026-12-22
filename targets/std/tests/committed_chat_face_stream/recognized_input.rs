//! Bind a controlled ASR result to PCM and submit through the current Chat Show.
use super::*;
use conduit_std_host as host;
#[path = "controlled_action.rs"]
pub(super) mod controlled;
#[path = "whisper.rs"]
pub(super) mod whisper;

pub(super) fn submit_question(
    committed: &conduit_std_host::CommittedForeValue<'_>,
    face: &Face,
    ingress: &BodyLiveForeQueue,
    text: &str,
    sequence: u64,
    captured: Option<&controlled::PreparedTurn>,
) -> Result<String, String> {
    let show = face_fixture::available_mask_show(face);
    let action = match captured {
        Some(turn) => turn.action(face, &show, sequence)?,
        None => controlled::controlled_turn(text, sequence).action(face, &show, sequence)?,
    };
    if captured.is_some() {
        let addresses = conduit_text::AddressSet::new(&["Pete", "Hey Pete", "Hey, Pete"]).unwrap();
        let addressed = addresses
            .detect_borrowed(&action.message().text)
            .map_err(|e| format!("{e:?}"))?;
        if addressed.is_some() != (sequence == 0) {
            return Err("expected an addressed first turn and an unaddressed follow-up".into());
        }
    }
    let unstarted = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
        committed.scope().fragment,
        "human",
        RunControl::default(),
        1,
        1,
    )
    .unwrap();
    assert!(action
        .submit_to_chat_input(committed, &show, &unstarted)
        .is_err());
    assert_eq!(unstarted.status().queue_accepted, 0);
    assert_eq!(
        action.submit_to_chat_input(committed, &show, ingress)?,
        BodyLiveForeAdmission::Accepted { sequence }
    );
    Ok(action.message().turn_identity.clone())
}

#[test]
fn spoken_action_keeps_exact_capture_interval_without_publishing_audio() {
    use conduit_chat::{ChatConnectionState, ChatFaceConfiguration, ChatFaceState};
    let mut chat = ChatFaceState::new(ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "History".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Connection".into(),
        maximum_history_items: 16,
        maximum_message_bytes: 256,
    })
    .unwrap();
    chat.set_connection(ChatConnectionState::Connected).unwrap();
    let face = chat.face().unwrap();
    let show = face_fixture::available_mask_show(&face);
    let first = controlled::controlled_turn("Hello", 1);
    let action = first.action(&face, &show, 1).unwrap();
    let interval = action.interval();
    assert_eq!(interval, first.qualified_turn().interval());
    assert_eq!(format!("{interval:?}"), "RecognitionInterval(..)");
    let later = controlled::controlled_turn("Hello", 2);
    assert_ne!(interval, later.qualified_turn().interval());
    let changed = controlled::controlled_samples("Hello", 1, &[1001; 160]);
    assert_ne!(interval, changed.qualified_turn().interval());
    let other_words = controlled::controlled_turn("Hallo", 1);
    assert_eq!(interval, other_words.qualified_turn().interval());
    assert_eq!(action.message().text, "Hello");
}
