//! Wall-clock soak of a prerecorded bounded stream through the existing cadence Plot.
use super::*;
use conduit_std_host::hosted_local_model::{HostedLocalModelAdapter, LocalModelAdapterTerminal};
use conduit_std_host::{ExternalForeDelivery, ExternalForeOutputAdapter, ExternalForeStreamConfig};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

const CALLS: u16 = 32;
const DELAY: Duration = Duration::from_millis(3800);

struct PacedModel {
    inner: Box<dyn HostedLocalModelAdapter>,
    pending: Option<(Instant, LocalModelAdapterTerminal)>,
    result: Vec<u8>,
    calls: u16,
    in_flight: Arc<AtomicBool>,
}

impl HostedLocalModelAdapter for PacedModel {
    fn offer(&self) -> &conduit_ai::LocalModelOffer {
        self.inner.offer()
    }

    fn current_pool_health(&self) -> conduit_core::PoolRealizationHealth {
        self.inner.current_pool_health()
    }

    fn execute(
        &mut self,
        _: &conduit_core::PlannedGear,
        _: &[u8],
        _: &mut Vec<u8>,
    ) -> LocalModelAdapterTerminal {
        panic!("cadence soak must dispatch the asynchronous model call")
    }

    fn begin_generation(
        &mut self,
        placement: &conduit_core::PlannedGear,
        input: &[u8],
        _: &mut Vec<u8>,
    ) -> Option<LocalModelAdapterTerminal> {
        assert!(self.pending.is_none(), "overlapping model calls");
        assert!(input.len() <= 4096);
        self.calls += 1;
        assert!(self.calls <= CALLS);
        self.result.clear();
        let result = if self.calls == 8 {
            LocalModelAdapterTerminal::ProviderLost
        } else {
            self.inner.execute(placement, input, &mut self.result)
        };
        self.pending = Some((Instant::now() + DELAY, result));
        self.in_flight.store(true, Ordering::Release);
        None
    }

    fn poll_generation(&mut self, output: &mut Vec<u8>) -> Option<LocalModelAdapterTerminal> {
        if Instant::now() < self.pending.as_ref()?.0 {
            return None;
        }
        let (_, result) = self.pending.take()?;
        self.in_flight.store(false, Ordering::Release);
        output.clear();
        output.extend_from_slice(&self.result);
        Some(result)
    }
}

#[derive(Default)]
struct Counts {
    attention: u32,
    reactions: u32,
    episodes: u16,
    lost: u16,
    produced_after_loss: bool,
    checkpoint_count: u16,
    maximum_checkpoint_bytes: usize,
    last_checkpoint: Vec<u8>,
    in_flight: Arc<AtomicBool>,
    attention_during_model: u32,
    reactions_during_model: u32,
    retained: u16,
}

impl ExternalForeOutputAdapter for Counts {
    fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
        if output.track != ConnectionTrack::Payload {
            return Ok(());
        }
        match output.front_port_id.as_str() {
            "attention" => {
                self.attention += 1;
                self.attention_during_model += u32::from(self.in_flight.load(Ordering::Acquire));
            }
            "reactions" => {
                self.reactions += 1;
                self.reactions_during_model += u32::from(self.in_flight.load(Ordering::Acquire));
            }
            "episodes" => {
                self.episodes += 1;
                let record = conduit_chat::EpisodeRecord::decode(&output.bytes)
                    .map_err(|error| format!("soak episode: {error:?}"))?;
                assert_eq!(*record.episode(), u64::from(self.episodes));
                self.retained += u16::from(*record.retained());
                match record.outcome() {
                    conduit_chat::EpisodeOutcome::ProviderLost(_) => self.lost += 1,
                    conduit_chat::EpisodeOutcome::Produced(_) => {
                        self.produced_after_loss |= self.lost > 0;
                    }
                }
            }
            "checkpoints" => {
                assert!(output.bytes.len() <= conduit_chat::MAXIMUM_EPISODE_CHECKPOINT_BYTES);
                let state = conduit_chat::EpisodeMemoryState::decode(&output.bytes)
                    .map_err(|error| format!("soak checkpoint: {error:?}"))?;
                assert_eq!(*state.completed(), u64::from(self.checkpoint_count));
                self.checkpoint_count += 1;
                self.maximum_checkpoint_bytes =
                    self.maximum_checkpoint_bytes.max(output.bytes.len());
                self.last_checkpoint.clear();
                self.last_checkpoint.extend_from_slice(&output.bytes);
            }
            port => return Err(format!("unexpected soak output {port}")),
        }
        Ok(())
    }
}

#[test]
#[ignore = "real wall-clock soak takes at least two minutes"]
fn prerecorded_cadence_soak_preserves_finite_work_and_trace_gap() {
    let in_flight = Arc::new(AtomicBool::new(false));
    let model = PacedModel {
        inner: common::fenced_model().0,
        pending: None,
        result: Vec::with_capacity(2560),
        calls: 0,
        in_flight: Arc::clone(&in_flight),
    };
    let seed = conduit_chat::initial_episode_memory();
    let mut harness = harness_with_seed(Box::new(model), &seed);
    let mut incoming = common::inputs(&[]);
    for i in 1..=u64::from(CALLS) {
        incoming.extend([
            frame_with_retention(i * 2 - 1, "The workshop test label is COPPER KITE.", true),
            frame_with_retention(i * 2, "What was the workshop test label?", true),
            trigger(i),
        ]);
    }
    let mut collector = Counts {
        in_flight,
        last_checkpoint: Vec::with_capacity(conduit_chat::MAXIMUM_EPISODE_CHECKPOINT_BYTES),
        ..Counts::default()
    };
    let control = RunControl::default().with_debug_body(common::context().body_id);
    let started = Instant::now();
    let report = harness.host.run_external_plot_stream_controlled_to(
        harness.fragment.clone(),
        &incoming,
        &mut collector,
        &mut std::io::sink(),
        &mut conduit_std_host::ThreadTimer,
        &control,
        ExternalForeStreamConfig { admission_batch: 1 },
    );
    let elapsed = started.elapsed();
    println!(
        "CONDUIT_PETE_SOAK_PROGRESS={}",
        serde_json::json!({
            "elapsed_millis": elapsed.as_millis(),
            "episodes": collector.episodes,
            "checkpoints": collector.checkpoint_count,
            "attention": collector.attention,
            "reactions": collector.reactions,
            "run_error": report.as_ref().err(),
        })
    );
    let report = report.unwrap();
    assert!(elapsed >= Duration::from_secs(120));
    assert_eq!(common::terminal(&report), &TerminalDisposition::Completed);
    assert_eq!(collector.episodes, CALLS);
    assert_eq!(collector.lost, 1);
    assert!(collector.produced_after_loss);
    assert!(collector.attention_during_model > 0);
    assert!(collector.reactions_during_model > 0);
    assert_eq!(collector.retained, CALLS);
    assert_eq!(collector.checkpoint_count, CALLS + 1);
    let checkpoint = conduit_chat::EpisodeMemoryState::decode(&collector.last_checkpoint).unwrap();
    assert_eq!(*checkpoint.completed(), u64::from(CALLS));
    let memory = checkpoint.memories().get();
    assert!(!memory.is_empty() && memory.len() <= 4);
    assert!(memory.iter().all(|episode| *episode.episode() != 1));
    let kernel = report.kernel.as_ref().unwrap();
    let ingress = kernel.external_fore_stream.unwrap();
    assert_eq!(usize::from(ingress.accepted), incoming.len());
    let history = kernel.debug_history.as_ref().unwrap();
    assert!(history.records.len() <= 128);
    let gap = history
        .gap
        .as_ref()
        .expect("bounded trace must disclose eviction");
    assert!(gap.dropped_records > 128);
    let replay = assert_debugger_gap(&harness, &report, history);
    if let Some(root) = std::env::var_os("CONDUIT_PETE_SOAK_ARTIFACTS") {
        let root = std::path::PathBuf::from(root);
        save_artifact(&root.join("replay.json"), &replay.encode().unwrap());
        save_artifact(&root.join("checkpoint.bin"), &collector.last_checkpoint);
    }
    let timeline = replay.timeline.as_ref().unwrap();
    let trace = timeline.trace.as_ref().unwrap();
    println!(
        "CONDUIT_PLOT_EVIDENCE={}",
        serde_json::json!({
            "proof_class": "wall-clock_prerecorded_fenced_model_soak",
            "plan": harness.plan_id,
            "play": kernel.active_play_id.as_str(),
            "elapsed_millis": elapsed.as_millis(),
            "synthetic_frame_clock_spacing_millis": 100,
            "maximum_model_in_flight": 1,
            "model_calls": collector.episodes,
            "provider_losses": collector.lost,
            "attention": collector.attention,
            "reactions": collector.reactions,
            "attention_during_model": collector.attention_during_model,
            "reactions_during_model": collector.reactions_during_model,
            "retained_delivered_episodes": collector.retained,
            "final_memory_entries": memory.len(),
            "ingress": ingress,
            "checkpoint_completed": checkpoint.completed(),
            "maximum_checkpoint_bytes": collector.maximum_checkpoint_bytes,
            "retained_debug_records": history.records.len(),
            "dropped_debug_records": gap.dropped_records,
            "first_retained_sequence": gap.first_retained_sequence,
            "replay_evicted_events": timeline.evicted_events,
            "replay_exact_reconstruction": replay.timeline_projection.as_ref().unwrap().exact_reconstruction,
            "replay_unavailable_parents": trace.missing_parent_sequences,
        })
    );
}

fn assert_debugger_gap(
    harness: &common::Harness,
    report: &conduit_std_host::StdRunReport,
    history: &conduit_kernel::debug_observation::HostedDebugHistory,
) -> conduit_browser_patchbay_workbench::RendererSnapshot {
    use std::collections::BTreeSet;

    let snapshot = super::super::pete_replay::snapshot(
        &harness.fragment,
        &harness.authoring,
        &common::context(),
        report,
    )
    .unwrap();
    let timeline = snapshot.timeline.as_ref().unwrap();
    let raw_gap = history.gap.as_ref().unwrap();
    let projected_gap = timeline.gap.as_ref().unwrap();
    assert_eq!(
        projected_gap.first_retained_sequence,
        raw_gap.first_retained_sequence
    );
    assert_eq!(projected_gap.dropped_records, raw_gap.dropped_records);
    assert!(
        !snapshot
            .timeline_projection
            .as_ref()
            .unwrap()
            .exact_reconstruction
    );

    let trace = timeline.trace.as_ref().unwrap();
    let available: BTreeSet<_> = timeline.events.iter().map(|event| event.sequence).collect();
    let missing: BTreeSet<_> = trace
        .steps
        .iter()
        .flat_map(|step| {
            let record = history
                .records
                .iter()
                .find(|record| record.sequence == step.sequence)
                .unwrap();
            record
                .causal_parent_sequence
                .into_iter()
                .chain(record.additional_parent_sequences.into_iter().flatten())
        })
        .filter(|parent| !available.contains(parent))
        .collect();
    assert!(!missing.is_empty());
    assert_eq!(
        trace
            .missing_parent_sequences
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        missing
    );
    snapshot
}

fn save_artifact(path: &std::path::Path, bytes: &[u8]) {
    use std::io::Write;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}
