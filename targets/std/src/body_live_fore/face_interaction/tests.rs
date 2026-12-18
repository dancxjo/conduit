//! Plan the shipped chat interface with its ordinary presentation output.
use super::*;
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};

const SOURCE: &str = include_str!("../../../../../plots/webchat/main.conduit");

fn chat_plan(source: &str) -> Plan {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_net::install_external_websocket_catalogs(&mut startup, &mut profile).unwrap();
    conduit_chat::install_browser_chat_catalogs(&mut startup, &mut profile).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot =
        expand_canonical_plot_for_authoring(&checked, "chat/browser-client", &profile).unwrap();
    // Offers here establish the sealed interface only. No browser or socket is opened.
    let mut host = crate::StdHost::new().advertisement().clone();
    let socket = conduit_net::browser_external_websocket_family();
    host.bases.clear();
    host.resources = vec![socket.resource];
    host.capabilities = conduit_chat::browser_chat_family().capabilities;
    host.capabilities.push(socket.capability);
    let hosts = [host];
    let placements = conduit_planner::default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let limits = plot
        .input_bindings
        .iter()
        .map(|binding| (PortDirection::Input, &binding.front_port_id))
        .chain(
            plot.output_bindings
                .iter()
                .map(|binding| (PortDirection::Output, &binding.front_port_id)),
        )
        .map(|(direction, port)| {
            let bytes = match port.as_str() {
                "interaction" => conduit_face::MAX_FACE_INTERACTION_BYTES,
                "face" => conduit_face::MAX_FACE_TOTAL_BYTES,
                "incoming-message" => {
                    conduit_net::MAXIMUM_EXTERNAL_WEBSOCKET_MESSAGE_BYTES as usize
                }
                other => panic!("unexpected chat port {other}"),
            };
            (
                ForeBoundaryKey {
                    direction,
                    front_port_id: port.clone(),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: bytes as u32,
                },
            )
        })
        .collect();
    conduit_planner::plan_expanded_authoring_with_options(
        &plot,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &Default::default(),
            line_candidates: &Default::default(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_net::MAXIMUM_EXTERNAL_WEBSOCKET_QUEUE_BYTES,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .unwrap()
}

#[test]
fn face_interaction_plan_binds_chat_input_alongside_face_output() {
    let plan = chat_plan(SOURCE);
    let ports = &plan.fragments[0].fore_ports;
    let input = ports
        .iter()
        .find(|p| p.direction == PortDirection::Input)
        .unwrap();
    let output = ports
        .iter()
        .find(|p| p.direction == PortDirection::Output)
        .unwrap();
    assert_eq!(output.front_port_id.as_str(), "face");
    let prepare = |owner| {
        BodyLiveForeQueue::for_face_interaction_plan(&plan, owner, RunControl::default(), 3)
    };
    assert!(prepare(&output.placement_id).is_err());
    let queue = prepare(&input.placement_id).unwrap();
    assert_eq!(queue.port(), input);
    assert_eq!(queue.status().queue_accepted, 0);
    assert!(queue.face_interaction_backing_bytes().is_some());

    let face = connected_chat_face();
    let bytes = terminal_chat_interaction(&face);
    assert!(queue.submit(&bytes).is_err());
    queue.mark_play_started();
    assert_eq!(
        queue.submit(&bytes).unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 0 }
    );
    assert_eq!(queue.submit(&bytes).unwrap(), BodyLiveForeAdmission::Full);
    queue.with_front(|front, _| assert_eq!(front, Some((0, bytes.as_slice()))));
    queue.acknowledge(0).unwrap();
    assert_eq!(queue.status().kernel_admitted, 1);

    let spoken = committed_spoken_chat_interaction(&face);
    assert_eq!(
        queue.submit(&spoken).unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 1 }
    );
    queue.with_front(|front, _| assert_eq!(front, Some((1, spoken.as_slice()))));
    queue.acknowledge(1).unwrap();
    assert_eq!(queue.status().kernel_admitted, 2);
}

#[test]
fn face_interaction_queue_admits_its_ledger_before_exposing_the_value() {
    use crate::spoken_face_mask::available_mask_show;
    let plan = chat_plan(SOURCE);
    let input = plan.fragments[0]
        .fore_ports
        .iter()
        .find(|port| port.direction == PortDirection::Input)
        .unwrap();
    let queue = BodyLiveForeQueue::for_face_interaction_plan(
        &plan,
        &input.placement_id,
        RunControl::default(),
        3,
    )
    .unwrap();
    queue.mark_play_started();
    let face = connected_chat_face();
    let show = available_mask_show(&face);
    let bytes = committed_spoken_chat_interaction(&face);
    let interaction = conduit_face::FaceInteraction::decode(&bytes).unwrap();
    let mut ledger = conduit_face::FaceInteractionLedger::new(1, 2).unwrap();
    assert_eq!(
        queue.submit(&bytes).unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 0 }
    );
    assert_eq!(
        queue
            .submit_face_interaction(&mut ledger, &face, &show, interaction.clone())
            .unwrap(),
        BodyLiveForeAdmission::Full
    );
    assert!(ledger.check_admit(&interaction).is_ok());
    queue.acknowledge(0).unwrap();

    let mut stale = face.clone();
    stale.revision += 1;
    assert!(queue
        .submit_face_interaction(&mut ledger, &stale, &show, interaction.clone())
        .is_err());
    assert!(ledger.check_admit(&interaction).is_ok());
    assert_eq!(
        queue
            .submit_face_interaction(&mut ledger, &face, &show, interaction.clone())
            .unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 1 }
    );
    queue.with_front(|front, _| {
        assert_eq!(front, Some((1, bytes.as_slice())));
        assert_eq!(
            ledger.check_admit(&interaction),
            Err(conduit_face::FaceInteractionRefusal::DuplicateDelivery)
        );
    });
}

#[test]
fn spoken_chat_retries_under_pressure_and_consumes_one_recognition_identity() {
    use crate::spoken_face_mask::{
        available_mask_show, CommittedSpokenTurn, SpokenChatAdmission, SpokenFaceSession,
    };
    let plan = chat_plan(SOURCE);
    let input = plan.fragments[0]
        .fore_ports
        .iter()
        .find(|port| port.direction == PortDirection::Input)
        .unwrap();
    let control = RunControl::default();
    let queue = BodyLiveForeQueue::for_face_interaction_plan(
        &plan,
        &input.placement_id,
        control.clone(),
        3,
    )
    .unwrap();
    assert!(SpokenChatAdmission::bind(&queue, &plan, &RunControl::default(), 3).is_err());
    let mut admission = SpokenChatAdmission::bind(&queue, &plan, &control, 3).unwrap();
    queue.mark_play_started();
    let face = connected_chat_face();
    let show = available_mask_show(&face);
    let mut session = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    let encoded = committed_spoken_message();
    let mut turn = |sequence| match session
        .route_committed_turn(&face, &show, &encoded, None, sequence)
        .unwrap()
    {
        CommittedSpokenTurn::Chat(turn) => turn,
        _ => panic!("expected a committed Chat turn"),
    };
    let mut ledger = conduit_face::FaceInteractionLedger::new(2, 2).unwrap();
    assert_eq!(
        queue.submit(&terminal_chat_interaction(&face)).unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 0 }
    );
    assert_eq!(
        admission
            .submit(&mut ledger, &face, &show, turn(1))
            .unwrap(),
        BodyLiveForeAdmission::Full
    );
    queue.acknowledge(0).unwrap();
    assert_eq!(
        admission
            .submit(&mut ledger, &face, &show, turn(1))
            .unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 1 }
    );
    queue.acknowledge(1).unwrap();
    assert_eq!(
        admission
            .submit(&mut ledger, &face, &show, turn(2))
            .unwrap_err(),
        "spoken Chat turn already admitted"
    );
    assert_eq!(queue.status().queue_accepted, 2);
}

#[test]
fn face_interaction_plan_refuses_an_additional_input() {
    let source = SOURCE
        .replace(
            ">> interaction: FaceInteraction...|",
            ">> interaction: FaceInteraction...|\n    >> incoming-message: WebSocketMessage...|",
        )
        .replace(
            "socket.recv >> incoming.source",
            "incoming-message >> incoming.source",
        );
    let plan = chat_plan(&source);
    let ports = &plan.fragments[0].fore_ports;
    let interaction = ports
        .iter()
        .find(|port| port.front_port_id.as_str() == "interaction")
        .unwrap();
    assert_eq!(
        ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input)
            .count(),
        2
    );
    assert!(BodyLiveForeQueue::for_face_interaction_plan(
        &plan,
        &interaction.placement_id,
        RunControl::default(),
        3
    )
    .is_err());
}

fn connected_chat_face() -> conduit_face::Face {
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
    chat.face().unwrap()
}

fn terminal_chat_interaction(face: &conduit_face::Face) -> Vec<u8> {
    use crate::terminal_face_mask::{TerminalFaceMask, TerminalMaskExecution};
    use crate::terminal_mask_execution::HostedTerminalMaskExecution;
    use conduit_face::{FaceInteraction, FaceInteractionArgument};

    let mut mask = TerminalFaceMask::prepare(face.clone(), 80, 24).unwrap();
    let mut play = HostedTerminalMaskExecution::new(crate::StdHost::new().advertisement()).unwrap();
    mask.present(&mut play, &mut std::io::sink()).unwrap();
    let interaction = FaceInteraction::new(
        face,
        mask.show().unwrap(),
        conduit_chat::CHAT_SEND_ACTION,
        conduit_chat::CHAT_MESSAGE_TARGET,
        vec![FaceInteractionArgument {
            name: conduit_chat::CHAT_MESSAGE_INPUT.into(),
            value_kind: conduit_face::UTF8_TEXT_VALUE_KIND.into(),
            value: b"What time is it?".to_vec(),
        }],
        0,
    )
    .unwrap();
    play.interact(interaction).unwrap().interaction.encode()
}

fn committed_spoken_message() -> Vec<u8> {
    use conduit_tongues::{
        committed_user_message, encode_committed_user_message, RecognitionEvent, SegmentId,
        TextRole,
    };
    let message = committed_user_message(&RecognitionEvent::CommittedSegment {
        role: TextRole::Recognition,
        segment_id: SegmentId("live-fore-chat-fixture".into()),
        text: "What did I tell you earlier?".into(),
        words: Vec::new(),
        language: None,
        speaker_id: None,
        confidence: None,
    })
    .unwrap()
    .unwrap();
    encode_committed_user_message(&message).unwrap()
}

fn committed_spoken_chat_interaction(face: &conduit_face::Face) -> Vec<u8> {
    use crate::spoken_face_mask::{available_mask_show, SpokenFaceSession};
    let show = available_mask_show(face);
    let session = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    let bytes = committed_spoken_message();
    session
        .submit_committed_chat(face, &show, &bytes, 1)
        .unwrap()
        .encode()
}
