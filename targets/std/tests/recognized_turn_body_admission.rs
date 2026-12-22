//! A synthetic Tongues turn isolates the Body admission boundary from live audio.
use conduit_body::{Body, BodyPlan, BodyPlotPlan, ResidentPlot};
use conduit_core::{BaseImplementationId, ConnectionTrack, OfferGeneration, PortDirection};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{
    body_execution::{BodyForeOutputAdapter, BodyRunRequest},
    ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter, RunControl, StdHost,
    StdHostComposition, StdHostConfig, ThreadTimer,
};
use conduit_tongues::{
    encode_recognition_event, project_encoded_committed_turn_text, SegmentId, StreamEvent,
    TextRole, MAXIMUM_COMMITTED_USER_MESSAGE_BYTES, MAXIMUM_RECOGNITION_EVENT_BYTES,
};
use std::collections::BTreeMap;

#[path = "../../../architecture/plot/tests/common/allocation_probe.rs"]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;

#[test]
fn committed_turn_projection_uses_only_fixed_storage() {
    let message = conduit_tongues::CommittedUserMessage {
        turn_identity: "tongues/fixture/turn".into(),
        role: "user".into(),
        source: "committed-external-speech".into(),
        text: "Hello, \"Pete\"!\nCafé.".into(),
    };
    let encoded = conduit_tongues::encode_committed_user_message(&message).unwrap();
    let mut invalid = encoded.clone();
    invalid.insert(1, b' ');
    let mut output = [0; conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES];
    let ((size, rejected), observed) = allocation_probe::observe(|| {
        let size = conduit_tongues::project_committed_turn_into(&encoded, &mut output).unwrap();
        let rejected = conduit_tongues::project_committed_turn_into(&invalid, &mut output);
        (size, rejected)
    });
    assert!(rejected.is_err());
    assert_eq!(&output[..size], message.text.as_bytes());
    assert_eq!((observed.allocations, observed.reallocations), (0, 0));
}

#[test]
fn recognized_turn_body_refuses_before_start_publication() {
    std::thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(check_recognized_turn_admission)
        .unwrap()
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

fn check_recognized_turn_admission() {
    let source = "plot turn (
        >> events: speech/recognition-event@1...|
        messages: ChatMessage...| >>
    ) {
        commit: speech/commit-recognized-turn
        events >> commit.events
        commit.message >> messages
    }";
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profiles).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authoring = expand_canonical_plot_for_authoring(&checked, "turn", &profiles).unwrap();

    let mut advertisement = StdHost::new_with_composition(
        StdHostConfig {
            host_id: "host/turn-fixture".into(),
            boot_id: "boot/turn-fixture".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
    )
    .advertisement()
    .clone();
    advertisement
        .capabilities
        .push(conduit_std_offers::recognized_turn_commit_offer());
    let hosts = [advertisement.clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authoring.expanded, &hosts).unwrap();
    let limits = BTreeMap::from([
        boundary(
            PortDirection::Input,
            "events",
            MAXIMUM_RECOGNITION_EVENT_BYTES,
        ),
        boundary(
            PortDirection::Output,
            "messages",
            MAXIMUM_COMMITTED_USER_MESSAGE_BYTES,
        ),
    ]);
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authoring,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .unwrap();

    let body = Body::born(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
        1,
        "sign/turn-born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(2, "sign/turn-woke".into()).unwrap();
    let [fragment] = plan.fragments.as_slice() else {
        panic!("one local fragment for the recognized turn");
    };
    let fragment = fragment.clone();
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body_plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan,
        }],
    )
    .unwrap();
    let input = ExternalForeInput {
        front_port_id: "events".into(),
        track: ConnectionTrack::Payload,
        bytes: encode_recognition_event(&StreamEvent::CommittedSegment {
            role: TextRole::Recognition,
            segment_id: SegmentId("fixture-turn".into()),
            text: "Hello, \"Pete\"!\nCafé.".into(),
            words: Vec::new(),
            language: None,
            speaker_id: None,
            confidence: None,
        })
        .unwrap(),
    };
    let mut host = StdHost::from_advertisement(advertisement.clone()).unwrap();
    let refusal = host
        .run_body_plan_with_fore_to_with_start(
            BodyRunRequest {
                wake: &wake,
                plan: &body_plan,
                control: &RunControl::default(),
                keyboard: None,
            },
            std::slice::from_ref(&input),
            false,
            &mut NoOutput,
            &mut std::io::sink(),
            &mut ThreadTimer,
            |_, _| panic!("refused preparation must never publish a Play"),
        )
        .err()
        .expect("Body admission refusal");
    assert_eq!(
        refusal,
        "Body Host Call is unsupported: conduit.host/recognized-turn-commit@1"
    );
    assert_eq!(host.advertisement(), &advertisement);

    let mut output = CapturedOutput::default();
    host.run_external_plot_to(
        fragment,
        &[input],
        &mut output,
        &mut std::io::sink(),
        &mut ThreadTimer,
    )
    .unwrap();
    let [message] = output.0.as_slice() else {
        panic!("one committed message on the standalone Fore");
    };
    assert_eq!(message.front_port_id.as_str(), "messages");
    assert_eq!(
        project_encoded_committed_turn_text(&message.bytes).unwrap(),
        "Hello, \"Pete\"!\nCafé.".as_bytes()
    );
    let another =
        conduit_tongues::encode_committed_user_message(&conduit_tongues::CommittedUserMessage {
            turn_identity: "tongues/later/turn".into(),
            role: "user".into(),
            source: "committed-external-speech".into(),
            text: "What did I say earlier?".into(),
        })
        .unwrap();
    check_committed_projection(&message.bytes, &another);
}

fn check_committed_projection(message: &[u8], later: &[u8]) {
    use conduit_std_host::{BodyLiveForeAdmission, BodyLiveForeQueue, RunControlRequestId};
    use std::{sync::mpsc, time::Duration};
    struct LiveOutput(mpsc::Sender<ExternalForeDelivery>);
    impl BodyForeOutputAdapter for LiveOutput {
        fn deliver(&mut self, value: &ExternalForeDelivery) -> Result<(), String> {
            self.0
                .send(value.clone())
                .map_err(|error| error.to_string())
        }
    }

    let source = r#"plot transcript (
        >> messages: ChatMessage...|
        words: Text...| >>
    ) {
        project: speech/committed-turn-to-text
        messages >> project.message
        project.text >> words
    }"#;
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profiles).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authoring = expand_canonical_plot_for_authoring(&checked, "transcript", &profiles).unwrap();
    let mut host = StdHost::new();
    let hosts = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authoring.expanded, &hosts).unwrap();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authoring,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &BTreeMap::from([
            boundary(
                PortDirection::Input,
                "messages",
                MAXIMUM_COMMITTED_USER_MESSAGE_BYTES,
            ),
            boundary(
                PortDirection::Output,
                "words",
                conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES,
            ),
        ]),
    )
    .unwrap();
    let control = RunControl::default();
    let queue = BodyLiveForeQueue::for_committed_speech_plan(&plan, control.clone(), 1, 2).unwrap();
    assert!(queue.submit(b"malformed").is_err());
    assert_eq!(
        queue.submit(message).unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 0 }
    );
    assert_eq!(queue.submit(later).unwrap(), BodyLiveForeAdmission::Full);
    let body = Body::born(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
        1,
        "sign/transcript-born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(2, "sign/transcript-woke".into()).unwrap();
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan,
        }],
    )
    .unwrap();
    let (send, receive) = mpsc::channel();
    let producer_queue = queue.clone();
    let stop = control.clone();
    let later_payload = later.to_vec();
    let producer = std::thread::spawn(move || {
        let run = || -> Result<_, String> {
            let first = receive
                .recv_timeout(Duration::from_secs(10))
                .map_err(|e| e.to_string())?;
            let accepted = producer_queue.submit(&later_payload)?;
            if accepted != (BodyLiveForeAdmission::Accepted { sequence: 1 }) {
                return Err("second turn was not accepted in order".into());
            }
            producer_queue.close()?;
            let second = receive
                .recv_timeout(Duration::from_secs(10))
                .map_err(|e| e.to_string())?;
            Ok([first, second])
        };
        let result = run();
        if result.is_err() {
            let _ =
                stop.request_stop(RunControlRequestId::new("stop/committed-speech-proof").unwrap());
        }
        result
    });
    let report = host
        .run_body_plan_with_live_fore_to(
            BodyRunRequest {
                wake: &wake,
                plan: &plan,
                control: &control,
                keyboard: None,
            },
            &queue,
            &mut LiveOutput(send),
            &mut std::io::sink(),
            &mut ThreadTimer,
        )
        .unwrap();
    assert_eq!(
        report.terminal,
        conduit_core::TerminalDisposition::Completed,
        "{:?}",
        report.failure
    );
    let output = producer.join().unwrap().unwrap();
    let status = report.live_fore_status.unwrap();
    assert_eq!(
        (status.queue_accepted, status.kernel_admitted, status.queued),
        (2, 2, 0)
    );
    assert!(status.close_requested && status.kernel_closed && status.play_terminal);
    for (index, (words, encoded)) in output.iter().zip([message, later]).enumerate() {
        assert_eq!(words.front_port_id.as_str(), "words");
        assert_eq!(words.sequence, index as u64);
        assert_eq!(
            words.bytes.as_slice(),
            project_encoded_committed_turn_text(encoded).unwrap()
        );
    }
    println!(
        "Body play={} projected both committed turns",
        report.play.active_play_id.as_str()
    );
}

fn boundary(
    direction: PortDirection,
    name: &str,
    bytes: usize,
) -> (ForeBoundaryKey, ConnectionQueueLimits) {
    (
        ForeBoundaryKey {
            direction,
            front_port_id: name.into(),
            track: ConnectionTrack::Payload,
        },
        ConnectionQueueLimits {
            item_capacity: 1,
            byte_capacity: bytes.try_into().unwrap(),
        },
    )
}

struct NoOutput;

impl BodyForeOutputAdapter for NoOutput {
    fn deliver(&mut self, _: &ExternalForeDelivery) -> Result<(), String> {
        panic!("refused preparation must never emit Fore output")
    }
}

#[derive(Default)]
struct CapturedOutput(Vec<ExternalForeDelivery>);

impl ExternalForeOutputAdapter for CapturedOutput {
    fn deliver(&mut self, value: ExternalForeDelivery) -> Result<(), String> {
        self.0.push(value);
        Ok(())
    }
}
