use super::*;
use crate::body_execution::{
    BodyFaceContributionObserver, BodyForeOutputAdapter, BodyRunRequest, BodyStartedAcknowledgment,
    ChatInteractionHost, CommittedFaceContribution, ImageBodyRunReport, PreparedChatReceipts,
    ReturnedFaceContribution,
};
use crate::spoken_face_mask::{available_mask_show, SpokenFaceSession};
use crate::{
    BodyLiveForeAdmission, BodyLiveForeQueue, ExternalForeDelivery, RunControl, ThreadTimer,
};
use conduit_body::{Body, BodyPlan, BodyPlotPlan, ResidentPlot};
use conduit_chat::{CHAT_MESSAGE_INPUT, CHAT_MESSAGE_TARGET, CHAT_SEND_ACTION};
use conduit_core::{BaseImplementationId, ConnectionTrack, PortDirection};
use conduit_face::{
    Face, FaceInteraction, FaceInteractionArgument, FaceInteractionDisposition,
    FaceInteractionLedger, MAX_FACE_INTERACTION_BYTES, MAX_FACE_TOTAL_BYTES, UTF8_TEXT_VALUE_KIND,
};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
use conduit_tongues::{
    committed_user_message, encode_committed_user_message, RecognitionEvent, SegmentId, TextRole,
};

const TYPED: &str = "Keep the cabinet label.";
const SPOKEN: &str = "What did I just say?";

mod streaming;

fn selected_chat(authored_roles: bool) -> (crate::StdHost, conduit_core::Plan) {
    use std::fmt::Write as _;
    let mut pins = String::new();
    for offer in conduit_std_offers::native_chat_face_offers()
        .into_iter()
        .chain([conduit_std_offers::native_chat_submit_offer()])
        .chain(authored_roles.then(conduit_std_offers::native_chat_authored_state_offer))
    {
        writeln!(
            pins,
            "  capability = {{kind: \"{}\", pinned_implementation: \"{}\"}}",
            offer.kind_id.as_str(),
            offer.implementation.implementation_id.as_str(),
        )
        .unwrap();
    }
    pins.push_str("  need =");
    let selected = host(
        &image(&SOURCE.replace("  need =", &pins)),
        "boot/native-chat-submit",
    )
    .unwrap();
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
    conduit_chat::install_browser_chat_catalogs(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile).unwrap();
    let source = r#"plot resident-chat (
                >> chat-interaction: FaceInteraction...|
                chat-face: Face...| >>
            ) {
                available: boolean/literal(value = true)
                connection: chat/current-connection
                submit: chat/submit(action = "chat/send", maximum-message-bytes = 64)
                chat: chat/state(maximum-message-bytes = 256)
                available.value >> connection.source
                connection.value >> chat.live
                chat-interaction >> submit.interaction
                submit.message >> chat.message
                chat.face >> chat-face
            }."#;
    let source = if authored_roles {
        source
            .replace(
                ">> chat-interaction: FaceInteraction...|",
                ">> chat-interaction: FaceInteraction...|\n                >> reply: SpeakableSegment...|\n                >> whole-message: Text...|",
            )
            .replace("chat: chat/state", "chat: chat/authored-state")
            .replace(
                "submit.message >> chat.message",
                "submit.message >> chat.human-message\n                reply >> chat.body-reply\n                whole-message >> chat.body-message",
            )
    } else {
        source.to_owned()
    };
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&source),
        &startup,
    )
    .unwrap();
    let authored =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "resident-chat", &profile)
            .unwrap();
    let hosts = core::slice::from_ref(selected.advertisement());
    let placements =
        conduit_planner::default_expanded_placements(&authored.expanded, hosts).unwrap();
    let bounds = [
        (
            "chat-interaction",
            PortDirection::Input,
            1,
            MAX_FACE_INTERACTION_BYTES,
        ),
        (
            "chat-face",
            PortDirection::Output,
            if authored_roles { 6 } else { 3 },
            MAX_FACE_TOTAL_BYTES,
        ),
    ]
    .into_iter()
    .chain(authored_roles.then_some((
        "reply",
        PortDirection::Input,
        1,
        conduit_chat::MAXIMUM_CHAT_REPLY_ENVELOPE_BYTES as usize,
    )))
    .chain(authored_roles.then_some(("whole-message", PortDirection::Input, 1, 256)))
    .map(|(name, direction, item_capacity, bytes)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: conduit_core::port_id(name),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity,
                byte_capacity: bytes as u32,
            },
        )
    })
    .collect();
    let cord_limits = authored
        .expanded
        .connections
        .iter()
        .map(|cord| {
            let bytes = match cord.source_port_id.as_str() {
                "message" => conduit_chat::MAXIMUM_CHAT_MESSAGE_BYTES,
                "value" => u32::from(conduit_core::BOOL_ENCODED_LEN),
                other => panic!("unexpected internal Chat fixture output {other}"),
            };
            (
                (
                    cord.source_gear_id.clone(),
                    cord.source_port_id.clone(),
                    cord.sink_gear_id.clone(),
                    cord.sink_port_id.clone(),
                ),
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: bytes,
                },
            )
        })
        .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
        &authored,
        hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &Default::default(),
            line_candidates: &Default::default(),
            connection_item_capacity: 1,
            connection_byte_capacity: 1,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &cord_limits,
        &bounds,
    )
    .unwrap();
    (selected, plan)
}

struct Owner<'a> {
    queue: &'a BodyLiveForeQueue,
    first: &'static str,
    receipts: PreparedChatReceipts,
    faces: Vec<Face>,
}

impl BodyForeOutputAdapter for Owner<'_> {
    fn accepts_patchbay_fore_output(&self) -> bool {
        true
    }

    fn chat_interaction_host(&mut self) -> Option<&mut dyn ChatInteractionHost> {
        Some(&mut self.receipts)
    }

    fn deliver(&mut self, delivery: &ExternalForeDelivery) -> Result<(), String> {
        if delivery.track == ConnectionTrack::Payload
            && delivery.front_port_id.as_str() != "chat-face"
        {
            return Err("Chat adapter received an unselected output".into());
        }
        Ok(())
    }

    fn observe_delivered(&mut self, delivery: &ExternalForeDelivery) -> Result<(), String> {
        if delivery.track != ConnectionTrack::Payload {
            return Ok(());
        }
        assert_eq!(delivery.front_port_id.as_str(), "chat-face");
        let face: Face = serde_json::from_slice(&delivery.bytes).unwrap();
        face.validate().unwrap();
        let show = available_mask_show(&face);
        let turn = match self.faces.len() {
            0 => Some(
                FaceInteraction::new(
                    &face,
                    &show,
                    CHAT_SEND_ACTION,
                    CHAT_MESSAGE_TARGET,
                    vec![FaceInteractionArgument {
                        name: CHAT_MESSAGE_INPUT.into(),
                        value_kind: UTF8_TEXT_VALUE_KIND.into(),
                        value: self.first.as_bytes().to_vec(),
                    }],
                    1,
                )
                .unwrap(),
            ),
            1 => {
                let session = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
                let message = committed_user_message(&RecognitionEvent::CommittedSegment {
                    role: TextRole::Recognition,
                    segment_id: SegmentId("fixture/second-chat-turn".into()),
                    text: SPOKEN.into(),
                    words: vec![],
                    language: None,
                    speaker_id: None,
                    confidence: None,
                })
                .unwrap()
                .unwrap();
                Some(
                    session
                        .submit_committed_chat(
                            &face,
                            &show,
                            &encode_committed_user_message(&message).unwrap(),
                            2,
                        )
                        .unwrap(),
                )
            }
            2 => {
                self.queue.close()?;
                None
            }
            _ => return Err("unexpected extra Chat Face".into()),
        };
        if let Some(turn) = turn {
            assert!(matches!(
                self.receipts.submit(&face, &show, turn)?,
                BodyLiveForeAdmission::Accepted { .. }
            ));
        }
        self.faces.push(face);
        Ok(())
    }
}

struct NoOtherContributions;
impl BodyFaceContributionObserver for NoOtherContributions {
    fn contribute(&mut self, _: CommittedFaceContribution) -> Result<(), ReturnedFaceContribution> {
        panic!("this fixture only admits the selected Chat Face Fore");
    }
}

fn fixture_owner<'a>(queue: &'a BodyLiveForeQueue, first: &'static str) -> Owner<'a> {
    Owner {
        queue,
        first,
        receipts: PreparedChatReceipts::prepare(queue.clone(), "fixture/chat").unwrap(),
        faces: Vec::with_capacity(3),
    }
}

fn submit_chat(first: &'static str) -> (ImageBodyRunReport, Vec<Face>, FaceInteractionLedger) {
    let (mut host, checked) = selected_chat(false);
    let resident = ResidentPlot::new(
        checked.source_document_id.clone(),
        checked.checked_plot_id.clone(),
    );
    let body = Body::born(
        resident.source_document_id.clone(),
        resident.checked_plot_id.clone(),
        1,
        "sign/chat-born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(1, "sign/chat-woke".into()).unwrap();
    let control = RunControl::default();
    let fore = checked.fragments[0]
        .fore_ports
        .iter()
        .find(|port| port.direction == PortDirection::Input)
        .unwrap();
    let queue = BodyLiveForeQueue::for_face_interaction_plan(
        &checked,
        &fore.placement_id,
        control.clone(),
        2,
    )
    .unwrap();
    let plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan: checked,
        }],
    )
    .unwrap();
    let mut owner = fixture_owner(&queue, first);
    let report = std::thread::scope(|scope| {
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let run = &control;
        scope.spawn(move || {
            if wait
                .recv_timeout(std::time::Duration::from_secs(10))
                .is_err()
            {
                let _ = run.request_stop(
                    crate::RunControlRequestId::new("proof/native-chat-stalled").unwrap(),
                );
            }
        });
        let result = host.run_selected_image_body_plan_with_resident_interactions_to(
            BodyRunRequest {
                wake: &wake,
                plan: &plan,
                control: &control,
                keyboard: None,
            },
            &[&queue],
            &mut owner,
            &mut Vec::new(),
            &mut ThreadTimer,
            &mut NoOtherContributions,
            |_, _| Ok(BodyStartedAcknowledgment::LifecycleOnly),
        );
        let _ = done.send(());
        result.unwrap()
    });
    assert!(
        !control.stop_requested(),
        "Chat fixture timed out after {} Face deliveries with queue {:?}",
        owner.faces.len(),
        queue.status()
    );
    assert_eq!(report.report().play.wake_id, wake.wake_id);
    assert!(queue.status().play_terminal);
    (report, owner.faces, owner.receipts.into_ledger())
}

#[test]
fn selected_image_retires_typed_and_spoken_chat_receipts_in_one_body_play() {
    let (report, faces, ledger) = submit_chat(TYPED);
    assert_eq!(
        report.report().terminal,
        conduit_core::TerminalDisposition::Completed
    );
    let [connected, first, second] = faces.as_slice() else {
        panic!("expected three distinct Chat Face revisions");
    };
    assert!(connected.revision < first.revision && first.revision < second.revision);
    assert!(first.text.iter().any(|item| item.text == TYPED));
    assert!(!first.text.iter().any(|item| item.text == SPOKEN));
    assert!(second.text.iter().any(|item| item.text == TYPED));
    assert!(second.text.iter().any(|item| item.text == SPOKEN));
    assert_eq!(ledger.queued_len(), 0);
    assert_eq!(ledger.evidence().len(), 2);
    for (evidence, expected) in ledger
        .evidence()
        .iter()
        .zip(["fixture/chat/0", "fixture/chat/1"])
    {
        assert!(matches!(
            &evidence.disposition,
            FaceInteractionDisposition::Accepted {operation_request_id}
                if operation_request_id == expected
        ));
    }
}

#[test]
fn selected_chat_message_bound_refuses_before_retiring_owner_receipt() {
    let text = "This deliberately longer message fits the owner limit but exceeds the selected Gear limit.";
    assert!((65..=256).contains(&text.len()));
    let (report, faces, ledger) = submit_chat(text);
    assert!(matches!(
        report.report().terminal,
        conduit_core::TerminalDisposition::Failed { .. }
    ));
    assert_eq!(
        report.report().kernel_failure.map(|failure| failure.code),
        Some(conduit_kernel::FailureCode::HostCallDenied)
    );
    assert_eq!(faces.len(), 1);
    assert_eq!(ledger.queued_len(), 1);
    assert!(ledger.evidence().is_empty());
}
