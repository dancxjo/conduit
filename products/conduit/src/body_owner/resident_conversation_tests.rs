//! A temporary owner journal and a real explicitly selected model. No live installation writes.
use super::*;
#[path = "resident_context_tests.rs"]
mod context;
#[path = "resident_encounter_tests.rs"]
mod encounter;
#[path = "resident_reply_tests.rs"]
mod reply;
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
use conduit_std_host::{StdHost, StdHostConfig};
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
    let source = include_str!("../../../../targets/std/profiles/linux-ambient.host.conduit")
        .replace(
            "127.0.0.1:18309",
            &weather.local_addr().unwrap().to_string(),
        );
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let template = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let source = crate::durable_host::selected_host_configuration::construction::source_for_offer(
        &template,
        selection.reviewed_offer(),
        true,
    )
    .unwrap();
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
    reopen(config, root)
}

fn reopen(config: StdHostConfig, root: &std::path::Path) -> StdHost {
    let installed =
        crate::durable_host::read_installation(&root.join("installation.json")).unwrap();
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
    // For recorded input discard every prepared Back and the owner that
    // committed the workset. Only retained Sources and selections survive.
    if questions.recorded.is_some() {
        let prior = owner.host.advertisement().clone();
        drop(owner);
        let config = StdHostConfig {
            host_id: prior.host_id,
            boot_id: "boot/recorded-resume".into(),
            offer_generation: conduit_core::OfferGeneration(1),
        };
        let fresh = reopen(config, &root);
        assert_ne!(fresh.advertisement().boot_id, prior.boot_id);
        owner = crate::durable_host::owner::resume_service(fresh, &root).unwrap();
        let resumed = owner.session.evidence();
        assert_eq!(resumed.body_id, current.body_id);
        assert_eq!(resumed.friendly_name, current.friendly_name);
        assert_eq!(
            resumed.body.workload_revision,
            current.body.workload_revision
        );
        assert_eq!(resumed.body.workset, current.body.workset);
        assert!(owner.session.realization().is_none());
    }
    let mailbox = owner.host.body_conversation_context_source().unwrap();
    let mut prepared = Some(encounter::prepare(&owner, "Pete", &["Buddy"]));
    let mut worker = owner.start_service_run(&root, 30_000, false, 0).unwrap();
    let until = Instant::now() + Duration::from_secs(40);
    let mut encounter = None;
    let mut readings = 0;
    let mut started = false;
    let mut expected_turn: Option<reply::Readout> = None;
    let mut answered = false;
    let mut submitted = 0;
    let speech_first = questions.recorded.is_some();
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
                    let current = encounter.get_or_insert_with(|| {
                        prepared.take().unwrap().bind(&owner.session).unwrap()
                    });
                    encounter::read_property(
                        &face,
                        mask.show().unwrap(),
                        &input,
                        property,
                        readings + 1,
                        current,
                        &owner,
                    );
                    readings += 1;
                }
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            started = true;
        }
        if let Some(turn) = expected_turn.as_mut() {
            if let Some(reply) = turn.progress(&owner) {
                assert!(!reply.trim().is_empty());
                eprintln!("Closed Chat reply in resident Play: {reply:?}");
                expected_turn = None;
                if submitted == 2 {
                    answered = true;
                    worker.request_lull().unwrap();
                }
            }
        }
        if started && submitted < 2 && expected_turn.is_none() {
            // Recorded speech must reach Chat without a typed greeting priming it.
            // Keep the opposite Mask order in the controlled run.
            let queue = submitted;
            let identity = if (submitted == 0) == speech_first {
                let Some(input) = questions.poll(3, "What are you doing right now?") else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let face = owner.local_face_snapshot().unwrap();
                let current = encounter.as_mut().unwrap();
                assert!(
                    current
                        .turn(&owner.session, Instant::now())
                        .unwrap()
                        .current_follow_up
                );
                send_recognition(&mut owner, &face, &input, current, queue)
            } else {
                let face = owner.local_face_snapshot().unwrap();
                send(&mut owner, &face, "How do tides work?", 1, queue)
            };
            submitted += 1;
            expected_turn = Some(reply::Readout::new(identity));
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

fn send(
    owner: &mut Owner,
    face: &conduit_face::Face,
    text: &str,
    sequence: u64,
    queue: u64,
) -> String {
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
    let receipt = owner.apply_runtime_chat_action(show, &interaction).unwrap();
    assert_eq!(receipt["queue_sequence"], queue);
    assert!(owner.apply_runtime_chat_action(show, &interaction).is_err());
    assert_eq!(
        receipt["turn_identity"],
        format!("face-interaction/{}/turn", interaction.identity.as_str())
    );
    receipt["turn_identity"].as_str().unwrap().to_owned()
}

// Submit a spoken Chat turn through the same live Fore, preserving its
// recognition identity all the way through the closed Body reply.
fn send_recognition(
    owner: &mut Owner,
    face: &conduit_face::Face,
    input: &PreparedTurn,
    encounter: &mut host::body_execution::spoken_encounter::OwnerEncounter<
        host::body_execution::spoken_follow_up::ActiveSpokenFollowUp,
    >,
    queue: u64,
) -> String {
    let (mask, _execution) = present(face);
    let show = mask.show().unwrap();

    use host::body_execution::spoken_encounter::{OwnerSpokenRoute, SpokenObservation};
    let turn = input.qualified_turn();
    let observation = || SpokenObservation {
        face,
        show,
        turn: &turn,
        sequence: 3,
        now: Instant::now(),
    };
    let reader =
        || host::spoken_face_mask::SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    let OwnerSpokenRoute::Chat(pending) = encounter
        .route(&owner.session, &mut reader(), observation())
        .unwrap()
    else {
        panic!("expected a current conversational follow-up")
    };
    let action = input.action(face, show, 3).unwrap();
    assert_eq!(pending.action(), &action);
    assert_eq!(
        action.message().text.trim(),
        "What are you doing right now?"
    );
    let receipt = owner.apply_runtime_chat_action(show, pending).unwrap();
    assert_eq!(receipt["queue_sequence"], queue);
    assert_eq!(
        receipt["interaction_id"],
        action.interaction().identity.as_str()
    );
    let advanced = owner.local_face_snapshot().unwrap().revision;
    assert_ne!(advanced, face.revision);
    let OwnerSpokenRoute::Chat(stale) = encounter
        .route(&owner.session, &mut reader(), observation())
        .unwrap()
    else {
        panic!("expected original route")
    };
    assert!(owner.apply_runtime_chat_action(show, stale).is_err());
    assert_eq!(owner.local_face_snapshot().unwrap().revision, advanced);
    assert_eq!(receipt["turn_identity"], action.message().turn_identity);
    receipt["turn_identity"].as_str().unwrap().to_owned()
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
