//! Transcript capture and deterministic clock completions are CPU fixtures.
//! Source, publication, binding and execution use the ordinary implementations.
#![cfg(feature = "construction")]
#[path = "../../../../architecture/plot/tests/common/allocation_probe.rs"]
mod allocation_probe;
#[path = "appliance_support/allocation_replay.rs"]
mod allocation_replay;
#[path = "appliance_support/allocation_sizes.rs"]
mod allocation_sizes;
#[global_allocator]
static ALLOCATOR: allocation_sizes::Allocator = allocation_sizes::Allocator;
#[allow(
    dead_code,
    reason = "the shared pulse transcript also supports assigned projections"
)]
#[path = "support/assignment.rs"]
mod assignment;
mod plan {
    pub const PREFIX: &str = "fixture/environment";
}
mod appliance_support;
#[path = "appliance_support/make_material.rs"]
mod make_material_tests;
#[path = "appliance_support/preparation.rs"]
mod preparation_tests;
#[allow(
    dead_code,
    reason = "the shared provider also exercises assignment admission"
)]
#[path = "support/pulse.rs"]
mod pulse;
#[path = "support/pulse_budget.rs"]
mod pulse_budget;
#[cfg(feature = "recording")]
#[path = "support/recording_capture.rs"]
mod recording_capture;
#[path = "appliance_support/software.rs"]
mod software_tests;
use conduit_core as c;
use conduit_environment_runtime::appliance::ApplianceBack as Driver;
use conduit_environment_runtime::{
    construction::compile,
    publication::{PublicationAcquisition, PublicationChannel as Channel},
};
use conduit_kernel::{self as k, scheduler::SchedulerStatus, ValueStorage};
const N: usize = 15;
const C: usize = 14;
#[test]
fn a_ready_capability_does_not_replace_authority_or_missing_implementations() {
    let source = compile(1, 0).unwrap();
    let (ready, effects) = pulse::ready(0);
    let mut software = software(&source);
    let mut host = appliance_support::advertisement(&source, &mut software, &ready);
    let bases = ["conduit.base/local@1".into()];
    assert!(source.plan_local(&host, &bases, &[]).is_err());
    let mut wrong = pulse::grant();
    wrong.boot_id = "wrong/boot".into();
    assert!(source.plan_local(&host, &bases, &[wrong]).is_err());
    source.plan_local(&host, &bases, &[pulse::grant()]).unwrap();
    host.capabilities
        .retain(|offer| offer.kind_id.as_str() != Channel::Reading.kind_id());
    assert!(source.plan_local(&host, &bases, &[pulse::grant()]).is_err());
    assert_eq!(effects.get(), 0);
}
#[test]
fn authored_appliance_commits_all_sensor_outcomes_through_the_production_kernel() {
    for scenario in 0..=6 {
        run(scenario, TestProfile::Single);
    }
}
#[test]
fn full_authored_overnight_workload_drains_with_a_small_value_store() {
    // Deterministic CPU clock completions; no physical sixteen-hour claim.
    for scenario in 0..=6 {
        run(scenario, TestProfile::Overnight);
    }
}
#[test]
fn compiled_make_material_commits_all_capture_outcomes_without_play_allocation() {
    for scenario in 0..=6 {
        run(scenario, TestProfile::Make);
    }
}
#[test]
fn consumed_make_material_commits_all_capture_outcomes_without_play_allocation() {
    for scenario in 0..=6 {
        run(scenario, TestProfile::Consumed);
    }
}
#[cfg(feature = "recording")]
#[test]
fn finite_authored_sampler_seals_each_committed_acquisition_inside_play() {
    for scenario in 0..=6 {
        run(scenario, TestProfile::Record);
    }
}

#[cfg(feature = "recording")]
#[test]
#[ignore = "requires an exact producer Host/Boot and new evidence file"]
fn export_one_committed_sampler_generation() {
    assert!(std::env::var_os("CONDUIT_SAMPLER_PROOF_HOST").is_some());
    assert!(std::env::var_os("CONDUIT_SAMPLER_PROOF_BOOT").is_some());
    let output = std::path::PathBuf::from(
        std::env::var_os("CONDUIT_SAMPLER_PROOF_OUTPUT").expect("sampler evidence path"),
    );
    assert!(output.is_absolute());
    let scenario = match std::env::var("CONDUIT_SAMPLER_PROOF_CAPTURE")
        .unwrap()
        .as_str()
    {
        "available" => 0,
        "timeout" => 2,
        _ => panic!("unsupported installed Recorder proof capture"),
    };
    run(scenario, TestProfile::Export(output));
}

enum TestProfile {
    Single,
    Overnight,
    Make,
    Consumed,
    #[cfg(feature = "recording")]
    Record,
    #[cfg(feature = "recording")]
    Export(std::path::PathBuf),
}
fn run(scenario: usize, profile: TestProfile) {
    let overnight = matches!(profile, TestProfile::Overnight);
    let consumed = matches!(profile, TestProfile::Consumed);
    let from_make = matches!(profile, TestProfile::Make | TestProfile::Consumed);
    #[cfg(feature = "recording")]
    let records = matches!(profile, TestProfile::Record | TestProfile::Export(_));
    let source = match &profile {
        TestProfile::Overnight => {
            conduit_environment_runtime::construction::compile_default().unwrap()
        }
        TestProfile::Make | TestProfile::Consumed => compile(4, 3000).unwrap(),
        #[cfg(feature = "recording")]
        TestProfile::Record => compile(4, 3000).unwrap(),
        #[cfg(feature = "recording")]
        TestProfile::Export(_) => compile(1, 0).unwrap(),
        TestProfile::Single => compile(1, 0).unwrap(),
    };
    let count = source.count;
    let period_ms = source.period_ms;
    let (ready, effects) = pulse::ready(scenario);
    let (mut software, software_memory) = allocation_probe::observe(|| software(&source));
    if scenario == 0 {
        eprintln!(
            "environment_software_ready_peak={}",
            software_memory.peak_bytes
        );
    }
    let host = appliance_support::advertisement(&source, &mut software, &ready);
    let (plan, planning_memory) = allocation_probe::observe(|| {
        source
            .plan_local(&host, &["conduit.base/local@1".into()], &[pulse::grant()])
            .unwrap()
    });
    assert!(c::verify_plan(&plan));
    let (lowered, lowering_memory) = allocation_probe::observe(|| {
        conduit_plan_lowering::lowering::lower_plan_fragment(&plan.fragments[0]).unwrap()
    });
    if scenario == 0 {
        // Isolate copies from Source checking's large transient catalogue. These
        // are host heap observations, not an MCU memory-admission claim.
        let (graph_copy, graph_memory) = allocation_probe::observe(|| source.expanded.clone());
        let (host_copy, host_memory) = allocation_probe::observe(|| host.clone());
        let (plan_copy, plan_memory) = allocation_probe::observe(|| plan.clone());
        drop((graph_copy, host_copy, plan_copy));
        eprintln!(
            "environment_appliance_host_heap graph_copy_peak={} host_copy_peak={} plan_copy_peak={} ordinary_planning_peak={} lowering_peak={}",
            graph_memory.peak_bytes, host_memory.peak_bytes, plan_memory.peak_bytes,
            planning_memory.peak_bytes, lowering_memory.peak_bytes,
        );
    }
    assert_eq!((lowered.nodes.len(), lowered.cords.len()), (N, C));
    let mut ready = Some(ready);
    let mut native_owner = None;
    let prepared = if consumed {
        use conduit_environment_runtime::appliance::make_material::ApplianceMakeMaterial;
        let material = ApplianceMakeMaterial::from_checked(&source, plan.clone()).unwrap();
        let frames: Vec<_> = material
            .placements()
            .iter()
            .map(appliance_support::compact_frame)
            .collect();
        let bytes = serde_json::to_vec(&material).unwrap();
        let material: ApplianceMakeMaterial = serde_json::from_slice(&bytes).unwrap();
        // Exact checked CPU fixture artifact; electrical authority remains the
        // separate actual retained provider binding before Plan retirement.
        let staged = unsafe { material.stage_for_boot(pulse::identity().boot_id) }.unwrap();
        assert_eq!(staged.plan(), &plan);
        native_owner = Some(
            pulse_budget::bind_budget(
                ready.take().unwrap(),
                staged.plan(),
                &staged.layout().lowered,
                count.try_into().unwrap(),
            )
            .unwrap(),
        );
        let prepared = staged
            .retire_plan()
            .prepare(|placement| {
                let (_, bytes) = frames.iter().find(|(id, _)| id == placement).ok_or(
                    conduit_environment_runtime::appliance::preparation::PreparationRefusal::Source,
                )?;
                serde_json::from_slice(bytes).map_err(|_| {
                    conduit_environment_runtime::appliance::preparation::PreparationRefusal::Source
                })
            })
            .unwrap();
        assert_eq!(prepared.scope.plan_id, plan.plan_id);
        prepared.prepared
    } else if from_make {
        use conduit_environment_runtime::appliance::make_material::ApplianceMakeMaterial;
        let material = ApplianceMakeMaterial::from_checked(&source, plan.clone()).unwrap();
        let bytes = serde_json::to_vec(&material).unwrap();
        let material: ApplianceMakeMaterial = serde_json::from_slice(&bytes).unwrap();
        // This CPU Root created the checked artifact itself. Actual native
        // possession is still bound independently below, after preparation.
        let prepared = unsafe { material.prepare_for_boot(pulse::identity().boot_id) }.unwrap();
        assert_eq!(prepared.plan, plan);
        prepared.prepared
    } else {
        conduit_environment_runtime::appliance::preparation::prepare(&source, &plan, &mut software)
            .unwrap()
    };
    let (mut owner, pulse_node) = native_owner.unwrap_or_else(|| {
        pulse_budget::bind_budget(
            ready.take().unwrap(),
            &plan,
            &prepared.lowered,
            count.try_into().unwrap(),
        )
        .unwrap()
    });
    assert_eq!(pulse_node, prepared.pulse_node);
    assert_eq!(
        prepared.kernel.values().reserved_storage_bytes(),
        conduit_environment_runtime::appliance::value_storage_bytes().unwrap()
    );
    let mut kernel = prepared.kernel;
    let mut selectors = prepared.selectors;
    let tick_node = prepared.tick_node;
    let mut drained = false;
    let mut waits = 0_u64;
    let mut acquisitions = PublicationAcquisition::prepare(pulse_node);
    #[cfg(feature = "recording")]
    let contract =
        records.then(|| conduit_dht11_observation::ObservationContract::prepare().unwrap());
    #[cfg(feature = "recording")]
    let mut recording = contract.as_ref().map(|contract| {
        recording_capture::Prepared::new(&plan, contract, count.try_into().unwrap())
    });
    let mut peak_items = 0;
    let mut peak_bytes = 0;
    let ((), allocation) = allocation_probe::observe(|| {
        for _ in 0..count * 2000 {
            if let Some(request) = kernel.next_host_request_matching(|request| {
                request.node != pulse_node || !acquisitions.has_pending()
            }) {
                let input = kernel.host_value(request.input.value).unwrap();
                let mut acquisition_tick = None;
                let bytes = if request.node == pulse_node {
                    Some(
                        block_on(owner.invoke_observing_acquisition(
                            request.node,
                            request.call,
                            request.request,
                            input,
                            |node, id| {
                                assert_eq!((node, id), (request.node, request.request));
                                assert!(acquisition_tick
                                    .replace(137 + acquisitions.committed() * period_ms)
                                    .is_none());
                            },
                        ))
                        .unwrap(),
                    )
                } else if request.node == tick_node {
                    assert_eq!(input, c::encode_monotonic_duration(period_ms));
                    waits += 1;
                    None
                } else {
                    selectors[usize::from(request.node.0)]
                        .as_mut()
                        .unwrap()
                        .select(input)
                        .unwrap()
                };
                let output = bytes.map(|bytes| {
                    k::BoundedValueRef::new(kernel.store_host_value(bytes).unwrap(), 1024).unwrap()
                });
                kernel
                    .complete_host_call(
                        request.node,
                        request.request,
                        k::HostCallOutcome {
                            disposition: k::HostCallDisposition::Completed,
                            output,
                            failure: None,
                        },
                    )
                    .unwrap();
                if request.node == pulse_node {
                    acquisitions
                        .complete_capture(request.node, request.request, acquisition_tick)
                        .unwrap();
                }
            }
            let status = kernel.step().unwrap();
            for driver in kernel.drivers() {
                let Driver::Publication(back) = driver else {
                    continue;
                };
                let Some(snapshot) = back.snapshot() else {
                    continue;
                };
                if snapshot.sequence <= acquisitions.committed() {
                    continue;
                }
                let acquisition = acquisitions.commit(&snapshot).unwrap();
                assert_eq!(
                    acquisition.sampled_at_boot_ms,
                    (scenario != 4).then_some(137 + (snapshot.sequence - 1) * period_ms)
                );
                #[cfg(feature = "recording")]
                if let Some(recording) = recording.as_mut() {
                    recording.append(&snapshot, acquisition.sampled_at_boot_ms);
                }
            }
            peak_items = peak_items.max(kernel.values().used_items());
            peak_bytes = peak_bytes.max(kernel.values().used_bytes());
            if status == SchedulerStatus::Drained {
                drained = true;
                break;
            }
        }
    });
    assert!(drained);
    assert!(!acquisitions.has_pending());
    assert_eq!(acquisitions.committed(), count);
    assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
    assert_eq!(effects.get(), count as usize * usize::from(scenario != 4));
    assert_eq!(waits, count);
    #[cfg(feature = "recording")]
    if let Some(recording) = recording.as_mut() {
        recording.verify(count.try_into().unwrap(), period_ms, 137, scenario);
        if let TestProfile::Export(output) = profile {
            let mut output = std::fs::File::create_new(output).unwrap();
            recording.export(&mut output);
        }
    }
    if overnight {
        eprintln!("overnight_post_step_peak_live_items={peak_items} overnight_post_step_peak_live_bytes={peak_bytes}");
        eprintln!("overnight_samples={count} period_ms={period_ms} logical_elapsed_ms={} value_slots=9 value_bytes=11716",waits*period_ms);
    }
    let expected = match scenario {
        0 | 1 | 5 | 6 => Channel::Reading,
        2 => Channel::CaptureTimeout,
        3 => Channel::ProviderFailure,
        _ => Channel::GeometryRefusal,
    };
    for driver in kernel.drivers() {
        if let Driver::Publication(back) = driver {
            if let Some(snapshot) = back.snapshot() {
                assert_eq!(snapshot.channel, expected);
                assert_eq!(snapshot.sequence, count);
                c::validate_canonical_structured_value(snapshot.canonical).unwrap();
            }
        }
    }
    assert_eq!(
        kernel
            .drivers()
            .iter()
            .filter(
                |driver| matches!(driver,Driver::Publication(back) if back.snapshot().is_some())
            )
            .count(),
        1
    );
}
fn block_on<F: core::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(value) => value,
        std::task::Poll::Pending => panic!("bounded transcript must finish immediately"),
    }
}

fn software(
    source: &conduit_environment_runtime::construction::ApplianceSource,
) -> conduit_environment_runtime::appliance::software::ReadySoftwareBacks {
    conduit_environment_runtime::appliance::software::ReadySoftwareBacks::prepare(
        source,
        pulse::identity().host_id,
        pulse::identity().boot_id,
    )
    .unwrap()
}
