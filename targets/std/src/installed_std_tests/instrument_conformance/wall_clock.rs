//! The same authored instrument, paced by the real clock and writing a file.
use super::{authored_instrument, reference_digest};
use crate::hosted_wav_artifact::WavArtifactSelection;
use crate::{KernelTimingPhase, RunControl, StdHost, ThreadTimer, TimerAdapter};
use conduit_core::{BaseImplementationId, SignId, TerminalDisposition};
use conduit_semantic_catalog::{AUDIO_RENDER_MAXIMUM_BLOCKS, DSP_DEMAND_MAXIMUM_FRAMES};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Clock {
    start: Option<Instant>,
    elapsed: Option<Duration>,
    waited: Duration,
    waits: usize,
}

impl TimerAdapter for Clock {
    fn observe_kernel_phase(&mut self, phase: KernelTimingPhase) {
        match phase {
            KernelTimingPhase::PreparationStarted => (),
            KernelTimingPhase::PlayStarted => self.start = Some(Instant::now()),
            KernelTimingPhase::PlayFinished => {
                self.elapsed = self.start.map(|start| start.elapsed())
            }
        }
    }

    fn wait(&mut self, duration: Duration) {
        let start = Instant::now();
        ThreadTimer.wait(duration);
        self.waited += start.elapsed();
        self.waits += 1;
    }

    fn monotonic_now_ms(&mut self) -> Option<u64> {
        ThreadTimer.monotonic_now_ms()
    }

    fn monotonic_now_micros(&mut self) -> Option<u64> {
        ThreadTimer.monotonic_now_micros()
    }
}

#[test]
#[ignore = "wall-clock WAV proof through cargo xtask check dsp-instrument-timing"]
fn clocked_instrument_retains_exact_pcm() {
    let directory = tempfile::Builder::new()
        .prefix("conduit-instrument-")
        .tempdir()
        .unwrap();
    let path = directory.path().join("instrument.wav");
    let mut host = StdHost::new();
    let selection = WavArtifactSelection::new(
        &path,
        host.advertisement().boot_id.clone(),
        host.advertisement().offer_generation,
    )
    .unwrap();
    let pool = selection.pool_id();
    host.attach_wav_artifact(selection).unwrap();
    let expanded = authored_instrument();
    let advertisement = host.advertisement();
    let pools: Vec<_> = advertisement
        .resources
        .iter()
        .filter(|item| {
            item.pool_id == pool
                || item.class_id.as_str()
                    == conduit_core::MONOTONIC_MILLISECOND_TIMER_RESOURCE_CLASS
        })
        .cloned()
        .collect();
    let signs: Vec<_> = (0..pools.len())
        .map(|i| SignId::from(format!("instrument/wav/{i}")))
        .collect();
    let observations = host
        .kernel_resources
        .observe_offers(advertisement, &pools, &signs)
        .unwrap();
    let plan_with = |grants: &[conduit_core::AuthorityGrant]| {
        conduit_planner::plan_expanded_canonical_with_selected_realizations(
            &expanded,
            conduit_planner::SelectedRealizationPlanning {
                hosts: std::slice::from_ref(advertisement),
                bases: &[BaseImplementationId::from("conduit.base/local@1")],
                requirements: &BTreeMap::new(),
                advertisements: &[],
                observations: &observations,
                policies: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
                authority_grants: grants,
            },
        )
    };
    assert!(matches!(
        plan_with(&[]),
        Err(conduit_planner::PlannerError::AuthorityGrantMissing(_))
    ));
    assert!(!path.exists());
    let grant = host
        .wav_artifact_authority_grant("grant/instrument/wav")
        .unwrap();
    let plan = plan_with(&[grant]).unwrap();
    assert!(conduit_core::verify_plan(&plan));
    assert_eq!(plan.expanded_plot_id, expanded.expanded_plot_id);
    let [fragment] = plan.fragments.as_slice() else {
        panic!("one local fragment")
    };
    for expected in [
        conduit_std_offers::DSP_DEMAND_IMPLEMENTATION,
        conduit_std_offers::AUDIO_WAV_ARTIFACT_IMPLEMENTATION,
        conduit_std_offers::AUDIO_RENDER_DEMAND_IMPLEMENTATION,
    ] {
        assert!(fragment
            .placements
            .iter()
            .any(|p| p.implementation_id.as_str() == expected));
    }
    let mut clock = Clock::default();
    let report = host
        .run_fragment_controlled_to(
            fragment.clone(),
            &mut std::io::sink(),
            &mut clock,
            &RunControl::default(),
        )
        .unwrap();
    assert!(
        matches!(
            report.observations.last().map(|o| &o.kind),
            Some(conduit_core::ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ),
        "{:?}",
        report.observations.last()
    );
    let kernel = report.kernel.unwrap();
    assert_eq!(kernel.post_play_start_allocations, 0);
    assert_eq!(
        kernel.value_allocation_capacity_before,
        kernel.value_allocation_capacity_after
    );
    assert!(kernel.playback.is_empty());
    let [artifact] = kernel.wav_artifacts.as_slice() else {
        panic!("one artifact")
    };
    assert!(artifact.completed);
    assert_eq!(artifact.blocks, AUDIO_RENDER_MAXIMUM_BLOCKS);
    assert_eq!(artifact.frames, DSP_DEMAND_MAXIMUM_FRAMES);
    let digest = reference_digest();
    assert_eq!(artifact.pcm_sha256.as_deref(), Some(digest.as_str()));
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.len(), 44 + artifact.frames as usize * 4);
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[22..24], &2u16.to_le_bytes());
    assert_eq!(&bytes[24..28], &48000u32.to_le_bytes());
    assert_eq!(&bytes[34..36], &16u16.to_le_bytes());
    assert_eq!(format!("{:x}", Sha256::digest(&bytes[44..])), digest);
    let elapsed = clock.elapsed.expect("installed Play phases");
    let _retained = directory.keep();
    eprintln!(
        "source {:?}, Play {:?}, kernel value capacities {:?}, {} decisions, {} kernel events",
        plan.source_document_id,
        kernel.active_play_id,
        kernel.value_allocation_capacity_after,
        kernel.decisions,
        kernel.kernel_events
    );
    eprintln!(
        "clocked WAV: {} frames, {:?} Play, {} waits taking {:?}, Plan {:?}, PCM {}, file {}",
        artifact.frames,
        elapsed,
        clock.waits,
        clock.waited,
        plan.plan_id,
        digest,
        path.display()
    );
}
