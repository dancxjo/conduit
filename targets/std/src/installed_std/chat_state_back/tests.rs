use super::*;
use crate::{ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter};
use conduit_core::{port_id, BaseImplementationId, ConnectionTrack, PortDirection};
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
};
use std::collections::BTreeMap;

#[test]
fn chat_input_refusal_is_distinct_from_admitted_storage_failure() {
    let malformed = ChatHostRefusal::State(ChatStateRefusal::MalformedMessage).outcome();
    let storage = ChatHostRefusal::Output.outcome();
    assert_eq!(malformed.disposition, HostCallDisposition::Denied);
    assert_eq!(storage.disposition, HostCallDisposition::Failed);
    assert_eq!(storage.failure.unwrap().code, FailureCode::StorageExhausted);
}

pub(in crate::installed_std) fn checked_plan() -> (crate::StdHost, conduit_core::Plan) {
    make_checked_plan(false)
}

fn make_checked_plan(authored_roles: bool) -> (crate::StdHost, conduit_core::Plan) {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profile = conduit_plot::ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
    conduit_chat::install_browser_chat_catalogs(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile).unwrap();
    let source = r#"plot steady-chat (
        >> line: Text...| <= 256B
        face: Face...| >>
    ) {
        available: boolean/literal(value = true)
        current: chat/current-connection
        chat: chat/state
        available.value >> current.source
        current.value >> chat.live
        line >> chat.message
        chat.face >> face
    }."#;
    let source = if authored_roles {
        source
            .replace(
                ">> line: Text...| <= 256B",
                ">> line: Text...| <= 256B\n        >> reply: Text...| <= 256B\n        >> segment: CommittedReplySpeech...|",
            )
            .replace(
                "chat: chat/state",
                "chat: chat/authored-state(maximum-history-items = 48)",
            )
            .replace(
                "line >> chat.message",
                "line >> chat.human-message\n        reply >> chat.body-message\n        segment >> chat.body-reply",
            )
    } else {
        source.to_string()
    };
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "steady-chat", &profile).unwrap();
    let mut host = crate::StdHost::new();
    host.install_test_capability(if authored_roles {
        conduit_std_offers::native_chat_authored_state_offer()
    } else {
        offer()
    });
    host.install_test_capability(crate::installed_std::chat_availability::literal_offer());
    host.install_test_capability(crate::installed_std::chat_availability::connection_offer());
    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let bounds = [
        ("line", PortDirection::Input, 256),
        (
            "face",
            PortDirection::Output,
            conduit_face::MAX_FACE_TOTAL_BYTES as u32,
        ),
    ]
    .into_iter()
    .chain(authored_roles.then_some(("reply", PortDirection::Input, 256)))
    .chain(authored_roles.then_some((
        "segment",
        PortDirection::Input,
        conduit_chat::MAXIMUM_CHAT_REPLY_EVENT_BYTES,
    )))
    .map(|(name, direction, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: port_id(name),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                // The Body report retains each acknowledged Face delivery.
                item_capacity: if direction == PortDirection::Output {
                    if authored_roles {
                        5
                    } else {
                        3
                    }
                } else {
                    1
                },
                byte_capacity,
            },
        )
    })
    .collect();
    let plan = plan_expanded_authoring_with_options(
        &authored,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 1,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &bounds,
    )
    .unwrap();
    (host, plan)
}

#[test]
fn selected_chat_state_publishes_canonical_faces_through_ordinary_fores() {
    let (mut host, plan) = checked_plan();
    let fragment = &plan.fragments[0];
    let placement = fragment
        .placements
        .iter()
        .find(|gear| gear.implementation_id.as_str() == IMPLEMENTATION)
        .unwrap();
    let (budget, peak_bytes) = funding::budget(placement).unwrap();
    let hosts = funding::prepare_body_hosts(&[fragment], fragment.placements.len(), true).unwrap();
    let workspace = hosts.iter().flatten().next().unwrap();
    assert!(workspace.retained_heap_bytes().unwrap() <= peak_bytes);
    assert!(workspace.bytes.len() <= budget.maximum_value_bytes as usize);
    let inputs = [
        b"What are you doing?".as_slice(),
        b"I am talking with you.".as_slice(),
    ]
    .map(|bytes| ExternalForeInput {
        front_port_id: port_id("line"),
        track: ConnectionTrack::Payload,
        bytes: bytes.to_vec(),
    });
    let mut faces = Collector::default();
    let report = host
        .run_external_plot_sequence_to(
            plan.fragments[0].clone(),
            &inputs,
            &mut faces,
            &mut Vec::new(),
            &mut crate::ThreadTimer,
        )
        .unwrap();
    assert_eq!(faces.0.len(), 3);
    assert!(faces
        .0
        .last()
        .unwrap()
        .text
        .iter()
        .any(|item| item.text == "I am talking with you."));
    assert!(faces
        .0
        .last()
        .unwrap()
        .text
        .iter()
        .any(|item| item.text == "Connected"));
    assert!(matches!(
        report.observations.last().map(|item| &item.kind),
        Some(conduit_core::ObservationKind::PlanTerminal {
            disposition: conduit_core::TerminalDisposition::Completed
        })
    ));
}

#[test]
fn authored_chat_records_roles_from_exact_input_ports() {
    let (mut host, plan) = make_checked_plan(true);
    assert_eq!(
        conduit_chat::CHAT_REPLY_EVENT_VALUE_KIND,
        conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND
    );
    assert_eq!(
        conduit_chat::MAXIMUM_CHAT_REPLY_EVENT_BYTES as usize,
        conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES
    );
    let segment = conduit_tongues::SpeakableSegment::new(
        "pete/reply/1".into(),
        0,
        "Ready.".into(),
        conduit_tongues::SpeechCommitReason::TonguesBoundary,
    )
    .unwrap();
    let inputs = [
        ("line", b"Same words.".to_vec()),
        ("reply", b"Same words.".to_vec()),
        (
            "segment",
            conduit_tongues::CommittedReplySpeech::Segment { reply: 0, segment }
                .encode()
                .unwrap(),
        ),
        (
            "segment",
            conduit_tongues::CommittedReplySpeech::Completed { reply: 0 }
                .encode()
                .unwrap(),
        ),
    ]
    .map(|(name, bytes)| ExternalForeInput {
        front_port_id: port_id(name),
        track: ConnectionTrack::Payload,
        bytes,
    });
    let mut faces = Collector::default();
    host.run_external_plot_sequence_to(
        plan.fragments[0].clone(),
        &inputs,
        &mut faces,
        &mut Vec::new(),
        &mut crate::ThreadTimer,
    )
    .unwrap();

    let final_face = faces.0.last().unwrap();
    let reply = final_face
        .text
        .iter()
        .find(|entry| entry.text == "Ready.")
        .unwrap();
    assert!(final_face.properties.iter().any(|property| {
        property.subject == reply.subject
            && property.name == conduit_chat::CHAT_REPLY_STREAM
            && property.value == conduit_face::FacePropertyValue::Text("pete/reply/1".into())
    }));
    assert!(final_face.properties.iter().any(|property| {
        property.subject == reply.subject
            && property.name == conduit_chat::CHAT_REPLY_COMPLETE
            && property.value == conduit_face::FacePropertyValue::Count(1)
    }));
    let roles: Vec<_> = final_face
        .text
        .iter()
        .filter(|item| item.text == "Same words.")
        .map(|item| {
            let role = final_face
                .properties
                .iter()
                .find(|property| {
                    property.subject == item.subject
                        && property.name == conduit_chat::CHAT_MESSAGE_AUTHOR_ROLE
                })
                .unwrap();
            role.value.clone()
        })
        .collect();
    assert_eq!(
        roles,
        [BodyChatRole::Human, BodyChatRole::Body].map(|role| {
            conduit_face::FacePropertyValue::Count(u64::from(
                conduit_chat::BodyChatRoleForm::encode(role)[0],
            ))
        })
    );
}

#[derive(Default)]
struct Collector(Vec<conduit_face::Face>);

impl Collector {
    fn record(&mut self, output: &ExternalForeDelivery) {
        if output.track == ConnectionTrack::Payload {
            let face: conduit_face::Face = serde_json::from_slice(&output.bytes).unwrap();
            face.validate().unwrap();
            self.0.push(face);
        }
    }
}

impl ExternalForeOutputAdapter for Collector {
    fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
        self.record(&output);
        Ok(())
    }
}

impl crate::body_execution::BodyForeOutputAdapter for Collector {
    fn deliver(&mut self, output: &ExternalForeDelivery) -> Result<(), String> {
        self.record(output);
        Ok(())
    }
}

#[test]
fn body_dispatches_chat_host_calls_to_the_exact_selected_workspace() {
    use conduit_body::{Body, BodyPlan, BodyPlotPlan, ResidentPlot};
    let (mut host, plan) = checked_plan();
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born(
        resident.source_document_id.clone(),
        resident.checked_plot_id.clone(),
        1,
        "sign/chat-born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "sign/chat-woke".into()).unwrap().1;
    let plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan,
        }],
    )
    .unwrap();
    let input = ExternalForeInput {
        front_port_id: port_id("line"),
        track: ConnectionTrack::Payload,
        bytes: b"I am talking with you.".to_vec(),
    };
    let mut faces = Collector::default();
    let report = host
        .run_body_plan_with_fore_to(
            crate::body_execution::BodyRunRequest {
                wake: &wake,
                plan: &plan,
                control: &crate::RunControl::default(),
                keyboard: None,
            },
            &[input],
            false,
            &mut faces,
            &mut Vec::new(),
            &mut crate::ThreadTimer,
        )
        .unwrap();
    assert_eq!(
        report.terminal,
        conduit_core::TerminalDisposition::Completed,
        "{:?}",
        report.failure
    );
    assert_eq!(report.play.wake_id, wake.wake_id);
    assert_eq!(faces.0.len(), 2);
    let face = faces.0.last().unwrap();
    assert!(face.text.iter().any(|item| item.text == "Connected"));
    assert!(face
        .text
        .iter()
        .any(|item| item.text == "I am talking with you."));
}

#[test]
fn authored_chat_drains_body_after_human_close_and_retries_exact_face_credit() {
    use conduit_kernel::ValueRef;

    let mut back = ChatStateBack::new(256);
    back.authored = true;
    let bytes = StepInputBytes::test_frame([None; 4], None);
    let mut human_closed =
        StepIo::test_frame([None; 4], [true, false, false, false], [None; 4], None, 8);
    assert_eq!(back.step(&mut human_closed, &bytes), StepOutcome::Progress);
    assert!(human_closed.test_consumed_closed(MESSAGE));

    let body = ValueRef {
        slot: 1,
        generation: 1,
        byte_len: 16,
    };
    let mut body_input = StepIo::test_frame(
        [None, None, Some(body), None],
        [false; 4],
        [None; 4],
        None,
        8,
    );
    assert_eq!(back.step(&mut body_input, &bytes), StepOutcome::Progress);
    let (request, call, _) = body_input.test_host_request().unwrap();
    assert_eq!(call, AUTHORED_BODY_CALL);

    let face = ValueRef {
        slot: 2,
        generation: 1,
        byte_len: 512,
    };
    let completion = Some((
        request,
        HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: Some(BoundedValueRef::new(face, 512).unwrap()),
            failure: None,
        },
    ));
    let mut pressured = StepIo::test_frame(
        [None; 4],
        [false; 4],
        [Some(511), None, None, None],
        completion,
        8,
    );
    assert_eq!(back.step(&mut pressured, &bytes), StepOutcome::Await);
    assert!(!pressured.test_host_completion_consumed());
    assert!(pressured.test_output(FACE).is_none());
    assert!(pressured.test_host_request().is_none());

    let mut ready = StepIo::test_frame(
        [None; 4],
        [false; 4],
        [Some(512), None, None, None],
        completion,
        8,
    );
    assert_eq!(back.step(&mut ready, &bytes), StepOutcome::Progress);
    assert!(ready.test_host_completion_consumed());
    assert_eq!(ready.test_output(FACE), Some(face));

    let mut body_closed =
        StepIo::test_frame([None; 4], [false, false, true, false], [None; 4], None, 8);
    assert_eq!(back.step(&mut body_closed, &bytes), StepOutcome::Progress);
    assert!(body_closed.test_consumed_closed(BODY_MESSAGE));
    let mut reply_closed =
        StepIo::test_frame([None; 4], [false, false, false, true], [None; 4], None, 8);
    assert_eq!(back.step(&mut reply_closed, &bytes), StepOutcome::Complete);
    assert!(reply_closed.test_consumed_closed(REPLY));
}

#[test]
fn funded_chat_workspace_serializes_the_full_reply_window() {
    use conduit_tongues::{CommittedReplySpeech, SpeakableSegment, SpeechCommitReason};

    let (_, plan) = make_checked_plan(true);
    let fragment = &plan.fragments[0];
    let placement = fragment
        .placements
        .iter()
        .find(|gear| selected(gear))
        .unwrap();
    let (budget, _) = funding::budget(placement).unwrap();
    let mut workspaces =
        funding::prepare_body_hosts(&[fragment], fragment.placements.len(), true).unwrap();
    let workspace = workspaces.iter_mut().flatten().next().unwrap();
    let backing = workspace.retained_heap_bytes().unwrap();
    for _ in 0..16 {
        workspace
            .execute(HUMAN_STATE_CALL, b"Earlier message.")
            .unwrap();
    }
    for ordinal in 0..32 {
        let segment = SpeakableSegment::new(
            "pete/reply/1".into(),
            ordinal,
            format!("Sentence {ordinal}."),
            SpeechCommitReason::TonguesBoundary,
        )
        .unwrap();
        let bytes = CommittedReplySpeech::Segment { reply: 0, segment }
            .encode()
            .unwrap();
        workspace.execute(REPLY_CALL, &bytes).unwrap();
    }
    let completion = CommittedReplySpeech::Completed { reply: 0 }
        .encode()
        .unwrap();
    let encoded = workspace.execute(REPLY_CALL, &completion).unwrap();
    assert!(encoded.len() <= budget.maximum_value_bytes as usize);
    let face: conduit_face::Face = serde_json::from_slice(encoded).unwrap();
    face.validate().unwrap();
    assert_eq!(workspace.retained_heap_bytes().unwrap(), backing);
    assert_eq!(workspace.state.history_len(), 48);
    let sentences: Vec<_> = face
        .text
        .iter()
        .filter(|row| row.text.starts_with("Sentence "))
        .collect();
    for (ordinal, row) in sentences.iter().enumerate() {
        assert_eq!(row.text, format!("Sentence {ordinal}."));
    }
    assert_eq!(sentences.len(), 32);
    assert!(face.properties.iter().any(|property| {
        property.subject == sentences.last().unwrap().subject
            && property.name == conduit_chat::CHAT_REPLY_COMPLETE
            && property.value == conduit_face::FacePropertyValue::Count(1)
    }));
}
