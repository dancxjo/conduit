//! Real operator-shaped frames and planning, with injected time/UART and a fenced model.
//! This measures request compatibility, not model quality or physical observations.
use super::{identity, receipt, wire_frame, CaptureContext, Provider};
use crate::commands::pete_std_cognition::{
    clock::ClockSource, frame_with_namespace_using, planning,
};
use conduit_core::{ConnectionTrack, TerminalDisposition};
use conduit_plot::rust_binding::NativeRustBinding;
use conduit_std_host::{
    ExternalForeInput, HostedFrameBack, RunControl, StdHost, StdHostComposition, StdHostConfig,
};
use serde_json::Value;

#[path = "../../../../../targets/std/tests/common_episode_loop/mod.rs"]
mod common;

const BASIS: &str = "clock/linux-monotonic@1/12345678-1234-4234-8234-123456789abc/0/0";
const CADENCED_NAMESPACE: &str = "0123456789abcdef0123";
const UTTERANCES: [&str; 2] = [
    "The hallway label is COPPER KITE.",
    "What was the hallway label?",
];

struct OperatorClock(u64);
impl ClockSource for OperatorClock {
    fn basis(&self) -> &str {
        BASIS
    }
    fn millis(&mut self) -> Result<u64, String> {
        let ticks = self.0;
        self.0 += 1;
        Ok(ticks)
    }
}

#[test]
fn ordinary_operator_clock_frames_fit_installed_model_and_checkpoint_bounds() {
    operator_budget(false, false);
}

#[test]
fn cadenced_operator_clock_frames_fit_installed_model_and_checkpoint_bounds() {
    operator_budget(true, false);
}

#[test]
fn cadenced_history_uses_the_installed_plan_and_commits_its_checkpoint() {
    operator_budget(true, true);
}

fn operator_budget(cadenced: bool, history: bool) {
    assert_eq!(BASIS.len(), 64);
    assert_eq!(CADENCED_NAMESPACE.len(), 20);
    let namespace = if cadenced { CADENCED_NAMESPACE } else { "" };
    let seed = conduit_chat::initial_episode_memory();
    let seed = if history {
        conduit_chat::episode_history_checkpoint::upgrade(&seed).unwrap()
    } else {
        seed
    };
    let authoring = if history {
        planning::authoring_cadenced_history(&seed)
    } else if cadenced {
        planning::authoring_cadenced(Some(&seed))
    } else {
        planning::authoring(Some(&seed))
    }
    .unwrap();
    let context = planning::context(&authoring).unwrap();
    let (model, requests) = common::fenced_model();
    let back = HostedFrameBack::new(
        conduit_pete::pete_cognition_inputs_offer(),
        conduit_pete::MAXIMUM_PETE_COGNITION_FRAME_BYTES as u32,
        conduit_chat::MAXIMUM_EPISODE_EXPERIENCE_BYTES as u32,
        conduit_pete::prepare_pete_experience_input_bytes,
    )
    .unwrap();
    let mode = if history {
        "cadenced_history"
    } else if cadenced {
        "cadenced"
    } else {
        "ordinary"
    };
    let prepare_host = if history {
        StdHost::new_with_local_model_frame_and_episode_history
    } else {
        StdHost::new_with_local_model_frame_and_episode_checkpoint
    };
    let mut host = prepare_host(
        StdHostConfig {
            host_id: format!("host/pete-clock-budget/{mode}").into(),
            boot_id: format!("boot/pete-clock-budget/{mode}").into(),
            offer_generation: conduit_core::OfferGeneration(1),
        },
        StdHostComposition::minimal(),
        model,
        back,
        &seed,
    )
    .unwrap();
    let fragment = if cadenced {
        planning::plan_cadenced(&mut host, &authoring, true)
    } else {
        planning::plan(&host, &authoring, true)
    }
    .unwrap();
    if history {
        let direct =
            conduit_std_host::InstalledRemoteFragment::prepare(host.advertisement(), &fragment, 1);
        assert!(
            matches!(direct, Err(ref error) if error.contains("uninstalled std implementation"))
        );
        let admitted = host.prepare_remote_fragment(&fragment).unwrap();
        assert_eq!(&admitted.identity().plan_id, &fragment.plan_id);
        host.release_remote_fragment(admitted).unwrap();
    }
    if history {
        for implementation in [
            "std/body-episode-history-memory-resume@1",
            "std/body-episode-history-retrieval-window@1",
            "std/body-episode-history-retrieval-context@1",
        ] {
            assert!(fragment
                .placements
                .iter()
                .any(|gear| gear.implementation_id.as_str() == implementation));
        }
    }
    let mut inputs = vec![ExternalForeInput {
        front_port_id: "context".into(),
        track: ConnectionTrack::Payload,
        bytes: conduit_chat::encode_body_conversation_context(&context).unwrap(),
    }];
    let selected = identity();
    let mut clock = OperatorClock(1_234_567_890);
    let mut frame_bytes = Vec::new();
    for (index, utterance) in UTTERANCES.into_iter().enumerate() {
        let revision = index as u64 + 1;
        let mut provider = Provider {
            bytes: wire_frame(2_400).into(),
            ..Provider::default()
        };
        let mut capture_receipt = Vec::new();
        let frame = frame_with_namespace_using(
            Some(&mut provider),
            CaptureContext {
                identity: Some(&selected),
                revision,
                namespace,
            },
            utterance.into(),
            index == 0,
            &mut clock,
            &mut capture_receipt,
        )
        .unwrap();
        assert!(
            frame.body().is_none(),
            "the operator supplies no safety sample"
        );
        assert!(matches!(
            frame.battery(),
            conduit_pete::PeteCognitionBatteryInput::Observed(_)
        ));
        assert_eq!(receipt(&capture_receipt)["clock"]["basis"], BASIS);
        let bytes = frame.encode().unwrap();
        frame_bytes.push(bytes.len());
        inputs.push(ExternalForeInput {
            front_port_id: "frames".into(),
            track: ConnectionTrack::Payload,
            bytes,
        });
        if cadenced {
            inputs.push(ExternalForeInput {
                front_port_id: "reflections".into(),
                track: ConnectionTrack::Payload,
                bytes: revision.to_le_bytes().to_vec(),
            });
        }
    }
    if history {
        let mut remote = host.prepare_remote_fragment(&fragment).unwrap();
        let step = |host: &mut StdHost,
                    fragment: &mut conduit_std_host::AdmittedRemoteFragment,
                    episodes: &mut Vec<conduit_std_host::ExternalForeDelivery>| {
            if let Some(request) = fragment.next_host_request() {
                if !fragment.complete_portable_host_call(request).unwrap() {
                    assert!(
                        host.complete_remote_voice_host_call(fragment, request, || false).unwrap(),
                        "unhandled cognition Host Call {}",
                        fragment.host_request_view(request).unwrap().contract_id.as_str()
                    );
                }
            }
            for port in ["reactions", "attention", "episodes", "checkpoints"] {
                while let Some(delivery) = fragment
                    .take_external_fore(port, ConnectionTrack::Payload)
                    .unwrap()
                {
                    if port == "episodes" {
                        episodes.push(delivery);
                    }
                }
            }
            fragment.step().unwrap()
        };
        let mut remote_episodes = Vec::new();
        let mut sequences = std::collections::BTreeMap::new();
        assert!(remote
            .admit_external_fore("unknown", ConnectionTrack::Payload, 0, b"")
            .is_err());
        for input in &inputs {
            let port = input.front_port_id.as_str();
            let sequence = sequences.entry(port).or_insert(0);
            assert!(matches!(
                remote
                    .admit_external_fore(port, input.track, *sequence, &input.bytes)
                    .unwrap(),
                conduit_kernel::scheduler::RemoteIngressOutcome::Accepted { .. }
            ));
            *sequence += 1;
            let mut yielded = false;
            for _ in 0..256 {
                if !matches!(
                    step(&mut host, &mut remote, &mut remote_episodes),
                    conduit_kernel::scheduler::SchedulerStatus::Progress { .. }
                ) {
                    yielded = true;
                    break;
                }
            }
            assert!(yielded);
        }
        for port in ["context", "frames", "reflections"] {
            remote
                .close_external_fore(port, ConnectionTrack::Payload)
                .unwrap();
        }
        let mut drained = false;
        for _ in 0..1024 {
            if step(&mut host, &mut remote, &mut remote_episodes)
                == conduit_kernel::scheduler::SchedulerStatus::Drained
            {
                drained = true;
                break;
            }
        }
        assert!(drained);
        let records = common::records(&remote_episodes);
        assert_eq!(records.len(), 2);
        assert_eq!(*records[1].recalled().get()[0].episode(), 1);
        host.release_remote_fragment(remote).unwrap();
        requests.lock().unwrap().clear();
    }
    let mut collector = common::Collector::default();
    let result = host.run_external_plot_sequence_controlled_to(
        fragment.clone(),
        &inputs,
        &mut collector,
        &mut Vec::new(),
        &mut common::NoopTimer,
        &RunControl::default(),
    );
    let requests = requests.lock().unwrap();
    let deliveries: Vec<_> = collector
        .0
        .iter()
        .filter(|item| item.front_port_id.as_str() == "episodes")
        .cloned()
        .collect();
    let checkpoints: Vec<_> = collector
        .0
        .iter()
        .filter(|item| item.front_port_id.as_str() == "checkpoints")
        .collect();
    println!(
        "CONDUIT_PETE_OPERATOR_CLOCK_BUDGET={}",
        serde_json::json!({
            "proof_class":"operator_full_frames_fenced_model_installed_kernel", "mode":mode,
            "clock_basis":BASIS, "clock_basis_bytes":BASIS.len(), "frame_namespace":namespace,
            "source_document_id":authoring.expanded.source_document_id.as_str(),
            "checked_plot_id":authoring.expanded.checked_plot_id.as_str(),
            "expanded_plot_id":authoring.expanded.expanded_plot_id.as_str(),
            "host_id":fragment.host_id.as_str(), "boot_id":fragment.boot_id.as_str(),
            "plan_id":fragment.plan_id.as_str(),
            "play_id":result.as_ref().ok().and_then(|r| r.kernel.as_ref()).map(|k| k.active_play_id.as_str()),
            "run_error":result.as_ref().err(), "frame_bytes":frame_bytes,
            "model_calls":requests.len(), "model_request_bytes":requests.iter().map(String::len).collect::<Vec<_>>(),
            "episode_deliveries":deliveries.len(),
            "checkpoint_bytes":checkpoints.iter().map(|item| item.bytes.len()).collect::<Vec<_>>(),
        })
    );
    let report = result.expect("operator-shaped frames fit the unchanged installed bounds");
    assert_eq!(common::terminal(&report), &TerminalDisposition::Completed);
    assert!(report.kernel.is_some());
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|request| request.len() <= 4096));
    let episodes = common::records(&deliveries);
    assert_eq!(episodes.len(), 2);
    assert!(episodes[0].recalled().get().is_empty());
    assert_eq!(episodes[1].recalled().get().len(), 1);
    assert_eq!(*episodes[1].recalled().get()[0].episode(), 1);
    assert_eq!(
        episodes[1].recalled().get()[0].observation(),
        episodes[0].observation()
    );
    for (index, (request, episode)) in requests.iter().zip(&episodes).enumerate() {
        assert_eq!(*episode.episode(), index as u64 + 1);
        assert_eq!(episode.body_id(), context.body_id.as_str());
        assert_eq!(episode.wake_id(), context.wake_id.as_str());
        assert_eq!(*episode.wake_sequence(), context.wake_sequence);
        assert_eq!(episode.observation().content(), UTTERANCES[index]);
        let request = common::request_data(request);
        assert_eq!(request["recalled"].as_array().unwrap().len(), index);
        if index == 1 {
            assert_eq!(request["recalled"][0]["episode"], 1);
        }
        let current = common::model_projection::expanded_model_evidence(
            &request["current_experience"],
            episode.observation().content(),
        );
        let archived: Value = serde_json::from_str(episode.evidence().as_deref().unwrap()).unwrap();
        let archived = common::model_projection::expanded_model_evidence(
            &archived,
            episode.observation().content(),
        );
        assert_eq!(current["evidence"].as_array().unwrap().len(), 3);
        assert_eq!(current["evidence"], archived["evidence"]);
        assert_eq!(current["revision"], archived["revision"]);
        assert_eq!(
            current["provenance_revision"],
            archived["provenance_revision"]
        );
        for item in current["evidence"].as_array().unwrap() {
            assert_eq!(item["observed_at"]["clock_basis"], BASIS);
        }
    }
    assert!(!checkpoints.is_empty());
    for checkpoint in &checkpoints {
        assert!(checkpoint.bytes.len() <= conduit_chat::MAXIMUM_EPISODE_CHECKPOINT_BYTES);
    }
    if history {
        let memory =
            conduit_chat::episode_history_checkpoint::recover(&checkpoints.last().unwrap().bytes)
                .unwrap();
        assert_eq!(*memory.completed(), 2);
        assert_eq!(memory.memories().get().len(), 1);
        assert_eq!(*memory.memories().get()[0].episode(), 1);
        return;
    }
    let memory =
        conduit_chat::decode_episode_checkpoint(&checkpoints.last().unwrap().bytes).unwrap();
    assert_eq!(*memory.completed(), 2);
    assert_eq!(memory.memories().get().len(), 1);
    assert_eq!(*memory.memories().get()[0].episode(), 1);
}

#[test]
fn cadenced_history_recalls_episode_one_after_five_turns_and_reopen() {
    use conduit_chat::episode_history_checkpoint::{recover, upgrade};
    use conduit_std_host::episode_checkpoint::EpisodeHistoryResidence;

    let seed = upgrade(&conduit_chat::initial_episode_memory()).unwrap();
    let authoring = planning::authoring_cadenced_history(&seed).unwrap();
    let context = planning::context(&authoring).unwrap();
    let path = std::env::temp_dir().join(format!(
        "conduit-pete-history-restart-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    std::fs::create_dir(&path).unwrap();
    let first = history_session(
        &context,
        &seed,
        "first",
        1_000,
        &[
            "The hallway label is COPPER KITE.",
            "The stove is off.",
            "The door is shut.",
            "The room is warm.",
            "The kettle is empty.",
        ],
        true,
    );
    let last = {
        let journal = EpisodeHistoryResidence::open(&path, &context).unwrap();
        let mut completed = 0;
        let mut last = None;
        for delivery in first
            .0
            .iter()
            .filter(|row| row.front_port_id.as_str() == "checkpoints")
        {
            let checkpoint = recover(&delivery.bytes).unwrap();
            if *checkpoint.completed() > completed {
                assert_eq!(*checkpoint.completed(), completed + 1);
                journal.commit(&delivery.bytes).unwrap();
                completed += 1;
                last = Some(delivery.bytes.clone());
            }
        }
        assert_eq!(completed, 5);
        last.unwrap()
    };
    let journal = EpisodeHistoryResidence::open(&path, &context).unwrap();
    let reopened = journal.recover().unwrap().unwrap();
    assert_eq!(last, reopened);
    assert!(reopened.len() > conduit_chat::MAXIMUM_EPISODE_CHECKPOINT_BYTES);
    assert!(reopened.len() <= conduit_chat::episode_history_checkpoint::MAXIMUM_HISTORY_BYTES);
    let history = recover(&reopened).unwrap();
    assert_eq!(history.memories().get().len(), 5);
    assert_eq!(*history.memories().get()[0].episode(), 1);
    let (resumed, requests) = history_session(
        &context,
        &reopened,
        "second",
        2_000,
        &["What was the hallway label?"],
        false,
    );
    let episodes: Vec<_> = resumed
        .iter()
        .filter(|row| row.front_port_id.as_str() == "episodes")
        .cloned()
        .collect();
    let episodes = common::records(&episodes);
    assert_eq!(episodes.len(), 1);
    assert_eq!(*episodes[0].episode(), 6);
    assert_eq!(*episodes[0].recalled().get()[0].episode(), 1);
    assert_eq!(requests.len(), 1);
    assert!(requests[0].len() <= 4096);
    let request = common::request_data(&requests[0]);
    assert_eq!(request["recalled"].as_array().unwrap().len(), 1);
    assert_eq!(request["recalled"][0]["episode"], 1);
    assert!(!requests[0].contains("The kettle is empty."));
    drop(journal);
    std::fs::remove_dir_all(path).unwrap();
}

fn history_session(
    context: &conduit_body::BodyConversationContext,
    seed: &[u8],
    boot: &str,
    ticks: u64,
    utterances: &[&str],
    retain: bool,
) -> (Vec<conduit_std_host::ExternalForeDelivery>, Vec<String>) {
    let authoring = planning::authoring_cadenced_history(seed).unwrap();
    let (model, requests) = common::fenced_model();
    let back = HostedFrameBack::new(
        conduit_pete::pete_cognition_inputs_offer(),
        conduit_pete::MAXIMUM_PETE_COGNITION_FRAME_BYTES as u32,
        conduit_chat::MAXIMUM_EPISODE_EXPERIENCE_BYTES as u32,
        conduit_pete::prepare_pete_experience_input_bytes,
    )
    .unwrap();
    let mut host = StdHost::new_with_local_model_frame_and_episode_history(
        StdHostConfig {
            host_id: "host/pete-history-restart".into(),
            boot_id: format!("boot/pete-history-restart/{boot}").into(),
            offer_generation: conduit_core::OfferGeneration(1),
        },
        StdHostComposition::minimal(),
        model,
        back,
        seed,
    )
    .unwrap();
    let fragment = planning::plan_cadenced(&mut host, &authoring, true).unwrap();
    let ingress = |port: &str, bytes| ExternalForeInput {
        front_port_id: port.into(),
        track: ConnectionTrack::Payload,
        bytes,
    };
    let mut inputs = vec![ingress(
        "context",
        conduit_chat::encode_body_conversation_context(context).unwrap(),
    )];
    let mut clock = OperatorClock(ticks);
    for (index, utterance) in utterances.iter().enumerate() {
        let revision = index as u64 + 1;
        let frame = frame_with_namespace_using(
            None::<&mut Provider>,
            CaptureContext {
                identity: None,
                revision,
                namespace: boot,
            },
            (*utterance).into(),
            retain,
            &mut clock,
            &mut Vec::new(),
        )
        .unwrap();
        inputs.push(ingress("frames", frame.encode().unwrap()));
        inputs.push(ingress("reflections", revision.to_le_bytes().to_vec()));
    }
    let mut collector = common::Collector::default();
    let result = host
        .run_external_plot_sequence_controlled_to(
            fragment,
            &inputs,
            &mut collector,
            &mut Vec::new(),
            &mut common::NoopTimer,
            &RunControl::default(),
        )
        .unwrap();
    assert_eq!(common::terminal(&result), &TerminalDisposition::Completed);
    let requests = requests.lock().unwrap().clone();
    (collector.0, requests)
}
