//! A temporary owner journal and a real explicitly selected model. No live installation writes.
use super::*;
#[path = "resident_context_tests.rs"]
mod context;
#[path = "resident_encounter_tests.rs"]
mod encounter;
use conduit_std_host as host;
#[path = "../../../../targets/std/tests/committed_chat_face_stream/controlled_action.rs"]
mod controlled;
#[path = "../../../../targets/std/tests/committed_chat_face_stream/whisper.rs"]
mod whisper;
use controlled::PreparedTurn;
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};

use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs,
};
use conduit_std_host::{
    hosted_local_model::{resource_offers, HostedLocalModelAdapter},
    StdHost, StdHostConfig,
};
use conduit_std_offers::installed_model as model;
use std::time::{Duration, Instant};

fn prepare(
    config: StdHostConfig,
    root: &std::path::Path,
    weather: &std::net::TcpListener,
) -> StdHost {
    use crate::{
        cli::{Cli, Command, HostCommand, HostServiceCommand},
        durable_host::{
            read_installation, selected_host_configuration, selected_model, write_json_atomic,
        },
    };
    use clap::Parser;
    let cli = Cli::try_parse_from([
        "conduit",
        "host",
        "service",
        "install",
        "release.json",
        "--state-dir",
        "fixture",
        "--selected-model",
        &std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").unwrap(),
        "--model-endpoint",
        &std::env::var("CONDUIT_PROOF_OLLAMA").unwrap(),
        "--model-memory-mib",
        "4096",
        "--model-profile",
        "stream-generate-turns",
    ])
    .unwrap();
    let Some(Command::Host {
        command:
            Some(HostCommand::Service {
                command: HostServiceCommand::Install { model, .. },
            }),
    }) = cli.command
    else {
        panic!("installed model options")
    };
    let selected_model::Change::Replace(selection) = selected_model::change(model).unwrap() else {
        panic!("explicit model selection")
    };
    let adapter = selection.initialize().unwrap();
    let offer = adapter.offer();
    let mut equipment = format!(
        "  base = {{kind: {:?}, implementation: {:?}, initialization: {{model_content_identity: {:?}}}}}\n  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
        model::BASE, model::LOCAL_MODEL_IMPLEMENTATION, offer.identity.model_content_identity,
        model::LLM_STREAM_GENERATE_TURNS_KIND, model::LOCAL_MODEL_IMPLEMENTATION,
    );
    for resource in resource_offers(&offer.limits) {
        let scale = match resource.class_id.as_str() {
            model::LOCAL_MODEL_MEMORY_RESOURCE => 1024 * 1024,
            model::LOCAL_MODEL_QUEUE_KIB_RESOURCE => 1024,
            _ => 1,
        };
        equipment.push_str(&format!(
            "  need = {{id: {:?}, class: {:?}, slots: {}, bytes: {}}}\n",
            resource.pool_id.as_str(),
            resource.class_id.as_str(),
            resource.capacity_units,
            u64::from(resource.capacity_units) * scale
        ));
    }
    for capability in conduit_std_offers::resident_chat_processing_offers()
        .into_iter()
        .chain([
            conduit_std_offers::resident_chat_face_offer(),
            conduit_std_offers::body_conversation_context_std_offer(),
        ])
    {
        equipment.push_str(&format!(
            "  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
            capability.kind_id.as_str(),
            capability.implementation.implementation_id.as_str()
        ));
    }
    let source = include_str!("../../../../targets/std/profiles/linux-ambient.host.conduit")
        .replace(
            "127.0.0.1:18309",
            &weather.local_addr().unwrap().to_string(),
        )
        .replace("slots: 1, bytes: 1}", "slots: 2, bytes: 2}")
        .replace("  limits =", &format!("{equipment}  limits ="));
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/resident-conversation".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    drop(adapter);
    let path = root.join("installation.json");
    let mut installation = read_installation(&path).unwrap();
    installation.selected_model = Some(*selection);
    write_json_atomic(&path, &installation).unwrap();
    let host_source = root.join("resident.host.conduit");
    let host_image = root.join("resident.image.json");
    fs::write(&host_source, source).unwrap();
    fs::write(&host_image, serde_json::to_vec(&image).unwrap()).unwrap();
    selected_host_configuration::configure_with_image(
        root,
        Some(&host_source),
        false,
        Some(&host_image),
    )
    .unwrap();
    let installed = read_installation(&path).unwrap();
    installed
        .selected_host_configuration
        .as_ref()
        .unwrap()
        .initialize_image(
            config,
            Some((root, &installed)),
            #[cfg(feature = "native-display")]
            None,
            #[cfg(feature = "native-display")]
            None,
        )
        .unwrap()
}

#[test]
#[ignore = "requires explicitly selected Ollama equipment"]
fn three_residents_share_one_owner_wake() {
    run_residents(None);
}

#[test]
#[ignore = "requires Ollama, Whisper and addressed clock, name and unaddressed activity clips"]
fn recorded_questions_share_one_owner_wake() {
    let mut adapter = whisper::whisper_adapter();
    let clips = [
        "CONDUIT_PROOF_CLOCK_PCM",
        "CONDUIT_PROOF_NAME_PCM",
        "CONDUIT_PROOF_ACTIVITY_PCM",
    ]
    .map(whisper::recorded_samples);
    std::thread::scope(|scope| {
        let (request, start) = sync_channel(1);
        let (ready, turns) = sync_channel(1);
        scope.spawn(move || {
            for (index, samples) in clips.iter().enumerate() {
                let Ok(sequence) = start.recv() else { return };
                assert_eq!(sequence, index as u64 + 1);
                let turn = whisper::whisper_turn(&mut adapter, samples, sequence);
                if ready.send(turn).is_err() {
                    return;
                }
            }
        });
        run_residents(Some((request, turns)));
    });
}

struct Questions {
    recorded: Option<(std::sync::mpsc::SyncSender<u64>, Receiver<PreparedTurn>)>,
    requested: bool,
}

impl Questions {
    fn poll(&mut self, sequence: u64, text: &str) -> Option<PreparedTurn> {
        let Some((request, turns)) = &self.recorded else {
            return Some(controlled::controlled_turn(text, sequence));
        };
        if !self.requested {
            request.try_send(sequence).unwrap();
            self.requested = true;
        }
        match turns.try_recv() {
            Ok(turn) => {
                self.requested = false;
                Some(turn)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => panic!("recognizer stopped"),
        }
    }
}

fn run_residents(recorded: Option<(std::sync::mpsc::SyncSender<u64>, Receiver<PreparedTurn>)>) {
    let mut questions = Questions {
        recorded,
        requested: false,
    };
    let (root, prior) = named_fixture("Pete Oakesworth");
    let retained = prior.session.evidence().clone();
    let config = StdHostConfig {
        host_id: prior.host.advertisement().host_id.clone(),
        boot_id: "boot/three-residents".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    };
    drop(prior);
    let weather = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    weather.set_nonblocking(true).unwrap();
    let host = prepare(config, &root, &weather);
    let mailbox = host.body_conversation_context_source().unwrap();
    let mut owner = Owner::resume(host, retained.clone()).unwrap();
    owner.restore_execution(&root).unwrap();
    let plots = [
        (
            include_str!("../../../../plots/ambient-home/main.conduit"),
            "ambient-resident",
        ),
        (
            include_str!("../../../../plots/patchbay/main.conduit"),
            "patchbay",
        ),
        (
            include_str!("../../../../plots/live-conversation/main.conduit"),
            "resident-chat-turns",
        ),
    ]
    .map(|(text, entry)| {
        let source = crate::plot_source::parse(text).unwrap();
        let expanded = source.expand_named_for_authoring(entry).unwrap();
        (source, expanded)
    });
    let sources = plots.each_ref().map(|(source, plot)| (source, plot));
    owner
        .commit_ready_workset_revision(&root, &retained, &sources)
        .unwrap();
    let current = state::load(&root).unwrap().unwrap();
    assert_eq!(current.body_id, retained.body_id);
    assert_eq!(current.body.workset.len(), 3);
    let mut prepared = Some(encounter::Encounter::new(&owner, "Pete", &[]));
    let mut worker = owner.start_service_run(&root, 30_000, false, 0).unwrap();
    let until = Instant::now() + Duration::from_secs(40);
    let mut encounter = None;
    let mut readings = 0;
    let mut started = false;
    let mut expected_turn = None;
    let mut answered = false;
    let mut spoken = false;
    while !worker.progress(&mut owner, &root).unwrap() {
        assert!(Instant::now() < until);
        if let Ok((stream, _)) = weather.accept() {
            drop(stream);
        }
        if !started
            && owner.runtime_chat.is_some()
            && owner.runtime_patchbay.is_some()
            && owner.current_home_fragment().is_some()
            && owner.current_chat_contribution().unwrap().is_some()
        {
            let face = owner.local_face_snapshot().unwrap();
            assert!(face
                .actions
                .iter()
                .any(|action| action.identity == conduit_chat::CHAT_SEND_ACTION
                    && action.availability.is_available()));
            assert!(face
                .properties
                .iter()
                .any(|property| property.name == "local-time"));
            let active = owner.session.realization().unwrap();
            assert_eq!(active.plan.plots.len(), 3);
            context::assert_started(&owner, &mailbox);
            if readings < 2 {
                let (question, property) = if readings == 0 {
                    ("Pete, what time is it?", "local-time")
                } else {
                    (
                        "Pete, what is your full name?",
                        conduit_face::BODY_CANONICAL_NAME_PROPERTY,
                    )
                };
                if let Some(input) = questions.poll(readings + 1, question) {
                    let (mask, _execution) = present(&face);
                    let current =
                        encounter.get_or_insert_with(|| prepared.take().unwrap().bind(&owner));
                    read_property(
                        &face,
                        mask.show().unwrap(),
                        &input,
                        property,
                        readings + 1,
                        current.turn(&owner),
                    );
                    current.admitted(&owner);
                    readings += 1;
                }
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            started = true;
            expected_turn = Some(send(&mut owner, &face, "Hello, how are you?", 1));
        }
        if let Some(turn) = expected_turn.as_deref() {
            if let Some(reply) = completed_reply(&owner, turn) {
                assert!(!reply.trim().is_empty());
                eprintln!("Closed Chat reply in resident Play: {reply:?}");
                expected_turn = None;
                if spoken {
                    answered = true;
                    worker.request_lull().unwrap();
                }
            }
        }
        if started && !spoken && expected_turn.is_none() {
            if let Some(input) = questions.poll(3, "What are you doing right now?") {
                let face = owner.local_face_snapshot().unwrap();
                let current = encounter.as_mut().unwrap();
                let turn = current.turn(&owner);
                assert!(turn.current_follow_up);
                expected_turn = Some(send_recognition(&mut owner, &face, &input, turn));
                current.admitted(&owner);
                spoken = true;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(started && answered, "{:?}", owner.last_execution);
    assert!(owner.session.realization().is_none());
    assert!(owner.runtime_chat.is_none() && owner.runtime_patchbay.is_none());
    assert_eq!(
        state::load(&root).unwrap().unwrap().body.state,
        BodyState::Lulled
    );
    fs::remove_dir_all(root).unwrap();
}

fn send(owner: &mut Owner, face: &conduit_face::Face, text: &str, sequence: u64) -> String {
    use conduit_face::{FaceInteraction, FaceInteractionArgument};
    use conduit_std_host::terminal_face_mask::TerminalMaskExecution;
    let (mask, mut execution) = present(face);
    let show = mask.show().unwrap();
    let action = face
        .actions
        .iter()
        .find(|a| a.identity == conduit_chat::CHAT_SEND_ACTION)
        .unwrap();
    let interaction = FaceInteraction::new(
        face,
        show,
        &action.identity,
        &action.target,
        vec![FaceInteractionArgument {
            name: action.arguments[0].name.clone(),
            value_kind: action.arguments[0].contract.value_kind.as_str().into(),
            value: text.as_bytes().to_vec(),
        }],
        sequence,
    )
    .unwrap();
    let interaction = execution.interact(interaction).unwrap().interaction;
    owner.apply_runtime_chat_action(show, &interaction).unwrap();
    assert!(owner.apply_runtime_chat_action(show, &interaction).is_err());
    format!("face-interaction/{}/turn", interaction.identity.as_str())
}

fn completed_reply(owner: &Owner, turn: &str) -> Option<String> {
    let fragment = owner.current_chat_contribution().unwrap()?.fragment();
    let matches = |p: &conduit_face::FaceProperty| matches!(&p.value, conduit_face::FacePropertyValue::Identity(id) if id == turn);
    if !fragment
        .properties
        .iter()
        .any(|p| p.name == conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY && matches(p))
    {
        return None;
    }
    Some(
        fragment
            .text
            .iter()
            .filter(|text| {
                fragment.properties.iter().any(|p| {
                    p.name == "chat/reply-to-turn" && p.subject == text.subject && matches(p)
                })
            })
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

// A qualified clip exercises the spoken Mask without claiming a
// microphone capture or acknowledging any speaker output.
fn read_property(
    face: &conduit_face::Face,
    show: &conduit_face::MaskShow,
    input: &PreparedTurn,
    property: &str,
    sequence: u64,
    encounter: host::spoken_face_mask::SpokenEncounterTurn<'_>,
) {
    use conduit_std_host::spoken_face_mask::{
        SpokenDelivery, SpokenFaceSession, SpokenTurnOutcome,
    };
    let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    assert!(reader.next_segment().unwrap().is_none());
    let turn = input.qualified_turn();
    let event = conduit_tongues::decode_recognition_event(turn.user_event().unwrap()).unwrap();
    let message = conduit_tongues::committed_user_message(&event)
        .unwrap()
        .unwrap();
    let subject = format!("body/{}", face.basis.body_id.as_ref().unwrap().as_str());
    let canonical = face
        .properties
        .iter()
        .find(|p| p.subject == subject && p.name == conduit_face::BODY_CANONICAL_NAME_PROPERTY)
        .unwrap();
    let conduit_face::FacePropertyValue::Text(name) = &canonical.value else {
        panic!("missing name")
    };
    assert_eq!(name, "Pete Oakesworth");
    let names = encounter.addresses;
    assert!(
        matches!(
            names.detect(&message.text).unwrap(),
            conduit_text::AddressDetection::Addressed(_)
        ),
        "missing address in {:?}",
        message.text
    );
    let routed = reader
        .route_encounter(face, show, &turn, encounter, sequence)
        .unwrap();
    assert!(
        matches!(
            routed,
            host::spoken_face_mask::SpokenRecognitionInteraction::Reading(_)
        ),
        "expected reading for {:?}",
        message.text
    );
    let packet = reader.next_segment().unwrap().unwrap();
    assert_eq!(packet.show_id, show.show_id.as_str());
    assert_eq!(packet.face_revision, face.revision);
    let Some(conduit_face::FaceUtteranceProvenance::Property(reference)) = packet.clause_provenance
    else {
        panic!("reading lacks property provenance")
    };
    assert_eq!(face.properties[*reference.index() as usize].name, property);
    if property == conduit_face::BODY_CANONICAL_NAME_PROPERTY {
        assert_eq!(packet.segment.text, "My name is Pete Oakesworth.");
    }
    eprintln!("Resident {property} reading: {:?}", packet.segment.text);
    let receipt = reader
        .acknowledge(SpokenDelivery::Cancelled)
        .unwrap()
        .unwrap();
    assert_eq!(receipt.outcome, SpokenTurnOutcome::Cancelled);
}

// Submit the second Chat turn through the same live Fore, preserving its
// recognition identity all the way through the closed Body reply.
fn send_recognition(
    owner: &mut Owner,
    face: &conduit_face::Face,
    input: &PreparedTurn,
    encounter: host::spoken_face_mask::SpokenEncounterTurn<'_>,
) -> String {
    let (mask, _execution) = present(face);
    let show = mask.show().unwrap();

    use host::spoken_face_mask::{SpokenFaceSession, SpokenRecognitionInteraction};
    let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    let SpokenRecognitionInteraction::Chat(action) = reader
        .route_encounter(face, show, &input.qualified_turn(), encounter, 3)
        .unwrap()
    else {
        panic!("expected a current conversational follow-up")
    };
    assert_eq!(action, input.action(face, show, 3).unwrap());
    assert_eq!(
        action.message().text.trim(),
        "What are you doing right now?"
    );
    let receipt = owner.apply_runtime_chat_action(show, &action).unwrap();
    assert_eq!(receipt["queue_sequence"], 1);
    assert_eq!(
        receipt["interaction_id"],
        action.interaction().identity.as_str()
    );
    let advanced = owner.local_face_snapshot().unwrap().revision;
    assert_ne!(advanced, face.revision);
    assert!(owner.apply_runtime_chat_action(show, &action).is_err());
    assert_eq!(owner.local_face_snapshot().unwrap().revision, advanced);
    action.message().turn_identity.clone()
}

fn present(
    face: &conduit_face::Face,
) -> (
    conduit_std_host::terminal_face_mask::TerminalFaceMask,
    conduit_std_host::terminal_mask_execution::HostedTerminalMaskExecution,
) {
    use conduit_std_host::terminal_face_mask::TerminalFaceMask;
    use conduit_std_host::terminal_mask_execution::HostedTerminalMaskExecution;
    let viewer = StdHost::new();
    let mut execution = HostedTerminalMaskExecution::new(viewer.advertisement()).unwrap();
    let mut mask = TerminalFaceMask::prepare(face.clone(), 100, 40).unwrap();
    mask.present(&mut execution, &mut Vec::new()).unwrap();
    (mask, execution)
}
