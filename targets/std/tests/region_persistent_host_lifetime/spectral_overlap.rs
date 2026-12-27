//! Same-Source serial and parallel spectral analysis on the public Std service.
//! Inputs and sinks are controlled. Each measured Step delegates exactly once
//! to the production DFT Back. No barrier, synthetic work or per-lane driving.
use super::super::overlap::now;
use super::*;
use conduit_ai::{
    fixed_numeric_dsp_back::FixedDspBack,
    fixed_numeric_dsp_catalog::{pure_dft320_contract, pure_dft320_offer, FixedDspOperation},
};
use conduit_observatory::lane_evidence::{render_lane_evidence, LaneEvidence, WorkerInterval};
use std::collections::BTreeMap;

const SPECTRA: &str = r#"plot stereo-spectrum {
    left_input: fixture/left
    left_transform: numeric/real-dft320
    left_output: fixture/first
    right_input: fixture/right
    right_transform: numeric/real-dft320
    right_output: fixture/second
    left_input.value >> left_transform.value
    left_transform.result >> left_output.value
    right_input.value >> right_transform.value
    right_transform.result >> right_output.value
}"#;

fn wall() -> u64 {
    now(libc::CLOCK_MONOTONIC)
}
fn cpu() -> u64 {
    now(libc::CLOCK_THREAD_CPUTIME_ID)
}
fn cpu_index() -> i32 {
    // SAFETY: sched_getcpu reads the current CPU without arguments or pointers.
    let id = unsafe { libc::sched_getcpu() };
    assert!(id >= 0);
    id
}
#[derive(Debug, Clone, Copy)]
struct Sample {
    interval: WorkerInterval,
    // Endpoint snapshots only. Neither affinity nor absence of migration
    // follows from matching CPU numbers.
    start_cpu: i32,
    end_cpu: i32,
}
type Probe = Arc<OnceLock<Sample>>;
type Transform = FixedDspBack<320, 322>;
struct Timed {
    inner: Transform,
    staged: Option<Sample>,
    commit: Probe,
}
impl StepBack<PORTS> for Timed {
    fn step(&mut self, io: &mut StepIo<PORTS>, input: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        self.staged = None;
        if io.input(Port(0)).is_none() || self.inner.committed_frames() != 0 {
            return self.inner.step(io, input);
        }
        // SAFETY: gettid takes no parameters, reads the calling thread ID.
        let tid = unsafe { libc::gettid() };
        let start_cpu = cpu_index();
        let start_ns = wall();
        let before = cpu();
        let result = self.inner.step(io, input);
        let cpu_ns = cpu() - before;
        let end_ns = wall();
        if self.prepared_output(Port(0)).is_some() {
            self.staged = Some(Sample {
                interval: WorkerInterval {
                    tid,
                    start_ns,
                    end_ns,
                    cpu_ns,
                    committed_ns: None,
                },
                start_cpu,
                end_cpu: cpu_index(),
            });
        }
        result
    }
    fn prepared_output(&self, port: Port) -> Option<&[u8]> {
        <Transform as StepBack<PORTS>>::prepared_output(&self.inner, port)
    }
    fn step_committed(&mut self) {
        <Transform as StepBack<PORTS>>::step_committed(&mut self.inner);
        if let Some(mut sample) = self.staged.take() {
            sample.interval.committed_ns = Some(wall());
            assert_eq!(self.inner.committed_frames(), 1);
            self.commit.set(sample).expect("duplicate spectral commit");
        }
    }
    fn cancel(&mut self) {
        self.staged = None;
        <Transform as StepBack<PORTS>>::cancel(&mut self.inner);
    }
}

// The real factory verifies the selected placement, budget and codec. This
// test wrapper adds only a fixed measurement record and a harness-owned probe.
struct Instrumented {
    owner: FixedNumericOperationFactory,
    probes: BTreeMap<PlacementId, Probe>,
}
impl KernelOperationFactory for Instrumented {
    fn implementation_id(&self) -> &ImplementationId {
        self.owner.implementation_id()
    }
    fn budget(&self, p: &PlannedGear) -> Result<KernelOperationBudget, String> {
        self.owner.budget(p)
    }
    fn prepare(
        &self,
        p: &PlannedGear,
        v: &mut HostedValueStore,
    ) -> Result<Box<dyn StepBack<PORTS> + Send>, String> {
        self.owner.prepare(p, v)
    }
    fn prepare_worker(
        &self,
        p: &PlannedGear,
        _: &mut HostedValueStore,
    ) -> Result<PreparedWorkerBack, String> {
        self.owner.budget(p)?;
        let commit = self
            .probes
            .get(&p.placement_id)
            .ok_or("unmeasured placement")?
            .clone();
        let inner =
            Transform::prepare_planned::<PORTS>(p, 2, FixedDspOperation::RealDft320, false)?;
        let heap = inner.worker_owned_heap_bytes();
        PreparedWorkerBack::new(
            Box::new(Timed {
                inner,
                commit,
                staged: None,
            }),
            heap,
        )
    }
}

fn spectral_setup(
    seen: &[Observed<322>; 2],
) -> (StdHost, conduit_plot::CheckedPlot, KernelOperationRegistry) {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    let kind = pure_dft320_contract().unwrap();
    startup
        .insert(KindSignature {
            kind: kind.kind_id.as_str().into(),
            startup_parameters: vec![],
        })
        .unwrap();
    profile.insert_kind(kind).unwrap();
    let inputs = impulses();
    setup_with(
        SPECTRA,
        startup,
        profile,
        pure_dft320_offer().unwrap(),
        &inputs,
        seen,
    )
}

#[derive(Debug, PartialEq)]
struct ResultFrame {
    source: SourceDocumentId,
    checked: CheckedPlotId,
    expanded: ExpandedPlotId,
    bits: [[u32; 322]; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trial {
    Reference,
    Measured,
    CancelBeforeDrive,
}

fn run(lanes: u8, trial: Trial) -> Option<ResultFrame> {
    let seen: [Observed<322>; 2] = Default::default();
    let (mut host, plot, mut registry) = spectral_setup(&seen);
    let init = wall();
    let mut service =
        InitializedRegionService::initialize(&mut host, RegionServiceConfig::new(lanes)).unwrap();
    let planning = wall();
    let hosts = std::slice::from_ref(service.advertisement().unwrap());
    let placements = conduit_planner::default_placements(&plot, hosts).unwrap();
    let draft = conduit_planner::plan_with_connection_limits(
        &plot,
        hosts,
        &placements,
        &["conduit.base/local@1".into()],
        1,
        16384,
    )
    .unwrap();
    if trial == Trial::CancelBeforeDrive {
        // The old offer shares the implementation. Neither a matching name
        // nor a copied pure revision upgrades its admitted semantic facts.
        let gear = draft.fragments[0]
            .placements
            .iter()
            .find(|p| p.kind_id.as_str() == "numeric/real-dft320")
            .unwrap();
        let legacy = conduit_ai::fixed_numeric_dsp_catalog::fixed_dsp_offer(
            FixedDspOperation::RealDft320,
            false,
        )
        .unwrap();
        let mut mixed = gear.clone();
        mixed.semantic_contract = legacy.semantic_contract;
        assert!(Transform::prepare_planned::<PORTS>(
            &mixed,
            2,
            FixedDspOperation::RealDft320,
            false
        )
        .is_err());
        let mut mixed = gear.clone();
        mixed.capability_id = legacy.capability_id;
        assert!(Transform::prepare_planned::<PORTS>(
            &mixed,
            2,
            FixedDspOperation::RealDft320,
            false
        )
        .is_err());
        assert!(
            Transform::prepare_planned::<PORTS>(gear, 2, FixedDspOperation::RealDft320, true)
                .is_err()
        );
    }
    let mut owners = FixedNumericOperationFactory::for_plan(&draft, &Default::default()).unwrap();
    assert_eq!(owners.len(), 1);
    let probes: BTreeMap<PlacementId, Probe> = draft.fragments[0]
        .placements
        .iter()
        .filter(|gear| gear.kind_id.as_str() == "numeric/real-dft320")
        .map(|gear| (gear.placement_id.clone(), Default::default()))
        .collect();
    assert_eq!(probes.len(), 2);
    let owner = owners.pop().unwrap();
    if trial == Trial::Reference {
        registry.install(owner).unwrap();
    } else {
        registry
            .install(Instrumented {
                owner,
                probes: probes.clone(),
            })
            .unwrap();
    }
    let prepare = wall();
    service
        .prepare_pure_regions(draft, 4096, &registry)
        .unwrap();
    let prepared = wall();
    let plan = service.prepared_plan().unwrap().clone();
    let held = service.current_resource_observations().unwrap();
    let base_bytes = service.control_backing_bytes();
    let start = wall();
    let mut execution = service.into_execution().unwrap();
    let activated = wall();
    let controller_bytes = execution.controller_backing_bytes();
    let play = execution.active_play().clone();
    if trial == Trial::CancelBeforeDrive {
        let receipt = execution.shutdown();
        retired(&receipt, &plan, &play);
        assert!(probes.values().all(|p| p.get().is_none()));
        assert!(seen.iter().all(|p| p.get().is_none()));
        assert!(receipt.workers.iter().all(|w| w
            .local_signs
            .iter()
            .all(|event| event.kind != conduit_kernel::KernelEventKind::BackCompleted)));
        return None;
    }
    let drive = wall();
    let controller_cpu = cpu();
    let process = now(libc::CLOCK_PROCESS_CPUTIME_ID);
    let mut rounds = 0;
    let mut pending = 0u64;
    while rounds < 64 {
        match execution.advance().unwrap() {
            RegionAdvance::Pending => {
                pending += 1;
                std::thread::yield_now()
            }
            RegionAdvance::Progress => (),
            RegionAdvance::RoundComplete => {
                rounds += 1;
                if execution.round_state().unwrap().is_drained() {
                    break;
                }
            }
        }
        assert!(wall() - drive < 10_000_000_000, "no bounded progress");
    }
    let process_cpu = now(libc::CLOCK_PROCESS_CPUTIME_ID) - process;
    let coordinator = cpu() - controller_cpu;
    let stop = wall();
    assert!(execution.round_state().unwrap().is_drained());
    let receipt = execution.shutdown();
    let end = wall();
    retired(&receipt, &plan, &play);
    check_delivery(&receipt, 0);
    let outputs = seen.map(|s| *s.get().expect("missing spectrum"));
    for bin in 0..=160 {
        let expected = if bin % 2 == 0 { 0.5 } else { -0.5 };
        assert_eq!(outputs[0][bin * 2], 1.);
        assert_eq!(outputs[0][bin * 2 + 1], 0.);
        assert!((outputs[1][bin * 2] - expected).abs() < 1e-6);
        assert!(outputs[1][bin * 2 + 1].abs() < 1e-6);
    }

    let managed: usize = receipt
        .workers
        .iter()
        .map(|worker| worker.memory.as_ref().unwrap().total_admitted_bytes)
        .sum();
    println!("spectral lanes={lanes} measured={} init_ns={} planning_ns={} prepare_ns={} activate_ns={} drive_ns={} retire_ns={} process_cpu_ns={process_cpu} controller_cpu_ns={coordinator} rounds={rounds} pending={pending} control_bytes={base_bytes} controller_bytes={controller_bytes} managed_worker_bytes={managed}",trial==Trial::Measured,planning-init,prepare-planning,prepared-prepare,activated-start,stop-drive,end-stop);
    if trial == Trial::Measured {
        let (a, b, overlap) = committed_overlap(&receipt, &held, &probes);
        let worker_cpu = a.cpu_ns + b.cpu_ns;
        println!("spectral_work lanes={lanes} dft_cpu_ns={worker_cpu} other_process_cpu_ns={} overlap_ns={overlap}",process_cpu.saturating_sub(worker_cpu));
    }
    Some(ResultFrame {
        source: plan.source_document_id,
        checked: plan.checked_plot_id,
        expanded: plan.expanded_plot_id,
        bits: outputs.map(|s| s.map(f32::to_bits)),
    })
}

#[test]
fn production_dft_steps_report_cpu_overlap_only_after_matched_commits() {
    // A single-core runner may report inconclusive. Only a positive measured
    // interval in the retained Linux report counts toward physical acceptance.
    let serial = run(1, Trial::Reference).unwrap();
    assert_eq!(serial, run(2, Trial::Reference).unwrap());
    assert_eq!(serial, run(1, Trial::Measured).unwrap());
    assert!(run(2, Trial::CancelBeforeDrive).is_none());
    for _ in 0..3 {
        assert_eq!(serial, run(2, Trial::Measured).unwrap());
    }
}

#[path = "installed_spectral.rs"]
mod installed;

fn impulses() -> [[f32; 320]; 2] {
    // The exact DFT of an impulse at zero is constant. At N/2 it alternates.
    let mut inputs = [[0.; 320]; 2];
    inputs[0][0] = 1.;
    inputs[1][160] = 0.5;
    inputs
}

fn committed_overlap(
    receipt: &RegionServiceRetirement,
    held: &[ResourceObservation],
    probes: &BTreeMap<PlacementId, Probe>,
) -> (WorkerInterval, WorkerInterval, u64) {
    let plan = receipt.plan.as_ref().unwrap();
    let play = receipt.active_play.as_ref().unwrap();
    let fragment = &plan.fragments[0];
    let lanes = fragment.execution_regions.len();
    assert_eq!(probes.len(), 2);
    let sample = |id: &PlacementId, probe: &Probe| {
        let region = fragment
            .execution_regions
            .iter()
            .find(|r| r.admitted_placements.contains(id))
            .unwrap();
        let reading = *probe.get().unwrap();
        println!(
            "committed_placement={} region={} cpu_start={} cpu_end={} interval={:?}",
            id.as_str(),
            region.region_id.as_str(),
            reading.start_cpu,
            reading.end_cpu,
            reading.interval
        );
        (&region.region_id, reading.interval)
    };
    let mut iter = probes.iter().map(|(id, p)| sample(id, p));
    let samples = [iter.next().unwrap(), iter.next().unwrap()];
    let pool = &fragment.execution_regions[0].lane_resource.pool_id;
    let reservation = [receipt.admission_observations.as_slice(), held]
        .map(|r| r.iter().find(|o| &o.pool_id == pool).unwrap());
    let view = render_lane_evidence(
        plan,
        LaneEvidence::Linux {
            play,
            reservation,
            samples,
        },
    )
    .unwrap();
    let [(_, a), (_, b)] = samples;
    assert_eq!(a.tid == b.tid, lanes == 1);
    let overlap = a.overlap_ns(b);
    if lanes == 1 {
        assert_eq!(overlap, 0)
    }

    println!("{view}");
    (a, b, overlap)
}
