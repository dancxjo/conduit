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

#[path = "resident_equipment_tests.rs"]
mod equipment;
use equipment::{prepare, reopen};
#[path = "resident_dialogue_tests.rs"]
mod dialogue;
#[path = "resident_room_tests.rs"]
mod room;

#[test]
#[ignore = "requires explicitly selected Ollama equipment"]
fn three_residents_share_one_owner_wake() {
    run_residents(None, None);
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
        run_residents(Some((request, turns)), None);
    });
}

struct Questions {
    recorded: Option<(std::sync::mpsc::SyncSender<u64>, Receiver<PreparedTurn>)>,
    requested: bool,
}

impl Questions {
    fn poll(&mut self, sequence: u64, text: &str) -> Option<PreparedTurn> {
        if self.recorded.is_none() {
            return Some(controlled::controlled_turn(text, sequence));
        }
        self.poll_recorded(sequence)
    }

    fn poll_recorded(&mut self, sequence: u64) -> Option<PreparedTurn> {
        let (request, turns) = self.recorded.as_ref().unwrap();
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

fn run_residents(
    recorded: Option<(std::sync::mpsc::SyncSender<u64>, Receiver<PreparedTurn>)>,
    mut output: Option<room::Output>,
) {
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
    let mut prepared = Some(encounter::prepare(&owner, "Pete", &["Buddy", "Hey Pete"]));
    let budget = if let Some(lab) = &output {
        lab.service_millis()
    } else {
        30_000
    };
    let mut viewer = Viewer::prepare();
    let mut worker = owner.start_service_run(&root, budget, false, 0).unwrap();
    let until = Instant::now() + Duration::from_millis(budget + 10_000);
    let mut encounter = None;
    let mut dialogue = dialogue::Dialogue::default();
    let mut readings = 0;
    let mut started = false;
    let mut expected_turn: Option<reply::Readout> = None;
    let mut answered = false;
    let mut submitted = 0;
    let mut awaiting_drain = false;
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
            if output.as_ref().is_some_and(|lab| lab.dialogue) {
                encounter = Some(prepared.take().unwrap().bind(&owner.session).unwrap());
            } else if readings < 2 {
                let (question, property) = if readings == 0 {
                    ("Pete, what time is it?", "local-time")
                } else {
                    (
                        "Pete, what is your full name?",
                        conduit_face::BODY_CANONICAL_NAME_PROPERTY,
                    )
                };
                if let Some(input) = questions.poll(readings + 1, question) {
                    let mask = viewer.present(&face);
                    let current = encounter.get_or_insert_with(|| {
                        prepared.take().unwrap().bind(&owner.session).unwrap()
                    });
                    let admitted = encounter::read_property(
                        &face,
                        mask.show().unwrap(),
                        &input,
                        (property, output.as_ref()),
                        readings + 1,
                        current,
                        &owner,
                    );
                    if readings == 0 {
                        if let Some(lab) = &output {
                            lab.opening_result(admitted);
                        }
                    }
                    readings += u64::from(admitted);
                }
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            started = true;
        }
        if let Some(lab) = output.as_mut().filter(|lab| lab.dialogue) {
            if started
                && !answered
                && dialogue.progress(
                    &mut owner,
                    encounter.as_mut().unwrap(),
                    &mut questions,
                    lab,
                    &mut viewer,
                )
            {
                answered = true;
                worker.request_lull().unwrap();
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        if let Some(turn) = expected_turn.as_mut() {
            if let Some(reply) = turn.progress(&owner, output.as_ref(), &mut viewer) {
                assert!(!reply.trim().is_empty());
                eprintln!("Closed Chat reply in resident Play: {reply:?}");
                expected_turn = None;
                if let Some(lab) = &output {
                    lab.finish();
                    awaiting_drain = true;
                }
            }
        }
        if awaiting_drain {
            let lab = output.as_mut().unwrap();
            if !lab.drained() {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            awaiting_drain = false;
            if lab.final_reply() {
                output = None;
            } else {
                lab.turn += 1;
            }
        }
        if submitted == 2 && expected_turn.is_none() && !answered {
            answered = true;
            worker.request_lull().unwrap();
        }
        if started && !answered && submitted < 2 && expected_turn.is_none() {
            // Recorded speech must reach Chat without a typed greeting priming it.
            // Keep the opposite Mask order in the controlled run.
            let queue = submitted;
            let identity = if output.is_some() || (submitted == 0) == speech_first {
                let cue = output
                    .as_ref()
                    .map_or((3, "What are you doing right now?"), |lab| {
                        (lab.turn, lab.expected())
                    });
                let Some(input) = questions.poll(cue.0, cue.1) else {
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
                send_recognition(&mut viewer, &mut owner, &face, &input, current, queue, cue)
            } else {
                let face = owner.local_face_snapshot().unwrap();
                send(
                    &mut viewer,
                    &mut owner,
                    &face,
                    "How do tides work?",
                    1,
                    queue,
                )
            };
            submitted += 1;
            expected_turn = Some(reply::Readout::new(identity));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    viewer.close();
    if let Some(lab) = output
        .as_ref()
        .filter(|lab| matches!(lab.limit, room::Limit::Deadline(_)))
    {
        assert!(
            started && worker.retained_clean_deadline(),
            "{:?}",
            owner.last_execution
        );
        dialogue.finish_deadline(lab);
    } else {
        assert!(started && answered, "{:?}", owner.last_execution);
    }
    assert!(owner.session.realization().is_none());
    assert!(owner.runtime_chat.is_none() && owner.runtime_patchbay.is_none());
    assert_eq!(
        state::load(&root).unwrap().unwrap().body.state,
        BodyState::Lulled
    );
    fs::remove_dir_all(root).unwrap();
}

fn send(
    viewer: &mut Viewer,
    owner: &mut Owner,
    face: &conduit_face::Face,
    text: &str,
    sequence: u64,
    queue: u64,
) -> String {
    use conduit_face::{FaceInteraction, FaceInteractionArgument};
    use conduit_std_host::terminal_face_mask::TerminalMaskExecution;
    let mask = viewer.present(face);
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
    let interaction = viewer.execution.interact(interaction).unwrap().interaction;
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
    viewer: &mut Viewer,
    owner: &mut Owner,
    face: &conduit_face::Face,
    input: &PreparedTurn,
    encounter: &mut host::body_execution::spoken_encounter::OwnerEncounter<
        host::body_execution::spoken_follow_up::ActiveSpokenFollowUp,
    >,
    queue: u64,
    (sequence, expected): (u64, &str),
) -> String {
    let mask = viewer.present(face);
    let show = mask.show().unwrap();

    use host::body_execution::spoken_encounter::{OwnerSpokenRoute, SpokenObservation};
    let turn = input.qualified_turn();
    let observation = || SpokenObservation {
        face,
        show,
        turn: &turn,
        sequence,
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
    let action = input.action(face, show, sequence).unwrap();
    assert_eq!(pending.action(), &action);
    let words = |s: &str| {
        s.split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
    };
    assert_eq!(words(&action.message().text), words(expected));
    let receipt = owner.apply_runtime_chat_action(show, pending).unwrap();
    assert_eq!(receipt["queue_sequence"], queue);
    assert_eq!(
        receipt["interaction_id"],
        action.interaction().identity.as_str()
    );
    let advanced = owner.local_face_snapshot().unwrap().revision;
    assert_ne!(advanced, face.revision);
    assert!(matches!(
        encounter.route(&owner.session, &mut reader(), observation()),
        Err(host::body_execution::spoken_encounter::EncounterRefusal::StaleObservation)
    ));
    // A new sequence still cannot authorize an obsolete Show.
    let OwnerSpokenRoute::Chat(stale) = encounter
        .route(
            &owner.session,
            &mut reader(),
            SpokenObservation {
                sequence: sequence + 1,
                ..observation()
            },
        )
        .unwrap()
    else {
        panic!("expected original route")
    };
    assert!(owner.apply_runtime_chat_action(show, stale).is_err());
    assert_eq!(owner.local_face_snapshot().unwrap().revision, advanced);
    assert_eq!(receipt["turn_identity"], action.message().turn_identity);
    receipt["turn_identity"].as_str().unwrap().to_owned()
}

use host::terminal_mask_execution::HostedTerminalMaskExecution;

// One observer and one checked Mask Plan per run. Every revision still
// runs a fresh presentation Play with its own acknowledged Show.
struct Viewer {
    execution: HostedTerminalMaskExecution,
    host: StdHost,
}

impl Viewer {
    fn prepare() -> Self {
        let host = StdHost::new();
        let execution = HostedTerminalMaskExecution::new(host.advertisement()).unwrap();
        Self { execution, host }
    }

    fn close(&mut self) {
        use host::terminal_face_mask::TerminalMaskExecution;
        self.execution
            .validate_current_host(self.host.advertisement())
            .unwrap();
        if self.execution.has_pending_play() {
            self.execution.close_without_input().unwrap();
        }
    }

    fn present(&mut self, face: &conduit_face::Face) -> host::terminal_face_mask::TerminalFaceMask {
        self.close();
        let mut mask =
            host::terminal_face_mask::TerminalFaceMask::prepare(face.clone(), 100, 40).unwrap();
        mask.present(&mut self.execution, &mut Vec::new()).unwrap();
        mask
    }
}
