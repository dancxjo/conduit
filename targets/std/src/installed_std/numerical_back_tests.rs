use super::*;
fn placement() -> PlannedGear {
    placement_for("0")
}
fn placement_for(error: &str) -> PlannedGear {
    placement_for_policy(error, "")
}
fn placement_for_policy(error: &str, policy: &str) -> PlannedGear {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let document = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&format!(
            "plot exact {{\n value: math/realize(request={{value:0.3,maximum-error:{error}}}{policy})\n}}\n")),
        &startup,
    )
    .unwrap();
    let plot = conduit_plot::expand_canonical_plot(&document, "exact", &profiles).unwrap();
    let mut host = crate::StdHost::new();
    host.prepare_numerical_realizations(&plot).unwrap();
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&plot, &hosts).unwrap();
    let map = std::collections::BTreeMap::new();
    conduit_planner::plan_expanded_canonical_with_options(
        &plot,
        &hosts,
        &choices,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &map,
            line_candidates: &std::collections::BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 8192,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
    )
    .unwrap()
    .fragments[0]
        .placements[0]
        .clone()
}
#[test]
fn initialized_factory_rejects_relabelled_or_changed_selected_offer() {
    let correct = placement();
    let back = admitted(&correct).unwrap();
    assert!(back.retained_capacity_bytes() >= back.result_bytes().len());
    assert!(budget(&correct).unwrap().value_bytes > 0);
    let mut invalid = vec![];
    let mut changed = correct.clone();
    changed.artifact_id = "foreign/artifact".into();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.implementation_id = INTEGER.into();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.execution_profile_id = "foreign/profile".into();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.capability_id = "foreign/capability".into();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.outputs.clear();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.semantic_contract.laws.clear();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.limits.max_queue_bytes = 1;
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.realization_properties.clear();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.configuration.push(changed.configuration[0].clone());
    invalid.push(changed);
    for changed in invalid {
        assert!(admitted(&changed).is_err());
        assert!(budget(&changed).is_err());
    }
    let mut values = HostedValueStore::new(1, 8192, 8192).unwrap();
    assert!(matches!(
        prepare(&correct, &mut values).unwrap(),
        InstalledBack::Numerical(_)
    ));
}

#[test]
fn point_factory_accepts_its_float_but_rejects_relabelled_arithmetic_order() {
    let correct = placement_for("0.000000000000001");
    assert_eq!(correct.implementation_id.as_str(), FLOAT);
    assert!(admitted(&correct).is_ok());
    let source = MathematicalValue::parse_literal("0.3", &mut ExactNumericWork::new(WORK)).unwrap();
    let a = ExactRational::parse_decimal("0.1", &mut ExactNumericWork::new(WORK)).unwrap();
    let b = ExactRational::parse_decimal("0.2", &mut ExactNumericWork::new(WORK)).unwrap();
    let tolerance =
        ExactRational::parse_decimal("0.000000000000001", &mut ExactNumericWork::new(WORK))
            .unwrap();
    let custom = PreparedNumericalRealization::prepare_binary64(
        &source,
        &[
            Binary64Operation::Constant(Box::new(a)),
            Binary64Operation::Constant(Box::new(b)),
            Binary64Operation::Add { left: 0, right: 1 },
        ],
        Binary64Rounding::NearestTiesEven,
        tolerance,
        Binary64AlgorithmLimits {
            maximum_steps: 32,
            maximum_retained_bytes: 1_000_000,
        },
        &mut ExactNumericWork::new(WORK),
    )
    .unwrap();
    let relabelled = offer(&custom).unwrap();
    let mut forged = correct;
    forged.capability_id = relabelled.capability_id;
    forged.realization_properties = relabelled.realization_properties;
    assert!(
        admitted(&forged).is_err(),
        "a point implementation cannot claim a different valid arithmetic program"
    );
}

fn demand_for(
    representation: NumericalRepresentationDemand,
    work: u64,
    backing: usize,
) -> NumericalDemandPolicy {
    NumericalDemandPolicy::Explicit(Box::new(NumericalConsumerDemand {
        precision: NumericalPrecisionDemand::Inherited,
        range: NumericalRangeDemand::Unrestricted,
        representation,
        rounding: None,
        overflow: NumericalOverflowDemand::Refuse,
        reproducibility: NumericalReproducibilityDemand::CanonicalCertificateReplay,
        maximum_admitted_limb_work: work,
        maximum_retained_payload_bytes: backing,
    }))
}

#[test]
fn demand_preflights_real_backing_and_work_without_losing_eligible_alternative() {
    let source = MathematicalValue::parse_literal("0.3", &mut ExactNumericWork::new(WORK)).unwrap();
    let request = NumericalRealizationRequest::new(source.clone(), ExactRational::ONE).unwrap();
    let exact = PreparedNumericalRealization::prepare(
        &source,
        NumericalAlgorithm::ExactRational,
        ExactRational::ONE,
        &mut ExactNumericWork::new(1),
    )
    .unwrap();
    let exact_bytes = exact.retained_payload_bytes();
    assert_eq!(
        PreparedNumericalRealization::closed_retained_payload_bound(
            &source,
            NumericalAlgorithm::ExactRational
        ),
        exact_bytes
    );
    let offered = offers(
        &request,
        &demand_for(NumericalRepresentationDemand::Any, 1, exact_bytes),
    )
    .unwrap();
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].implementation.implementation_id.as_str(), EXACT);
    let exact_only = offers(
        &request,
        &demand_for(
            NumericalRepresentationDemand::ExactRational,
            1,
            exact_bytes - 1,
        ),
    )
    .unwrap_err();
    assert!(exact_only.contains("Backing"), "{exact_only}");
    let algorithm = NumericalAlgorithm::Binary64 {
        rounding: Binary64Rounding::NearestTiesEven,
    };
    let prepared = PreparedNumericalRealization::prepare(
        &source,
        algorithm,
        ExactRational::ONE,
        &mut ExactNumericWork::new(WORK),
    )
    .unwrap();
    let bytes = prepared.retained_payload_bytes();
    let spent = prepared.spent_limb_work();
    assert!(spent > 0);
    assert_eq!(
        PreparedNumericalRealization::closed_retained_payload_bound(&source, algorithm),
        bytes
    );
    let demand = demand_for(NumericalRepresentationDemand::Binary64, spent, bytes);
    let offered = offers(&request, &demand).unwrap();
    assert_eq!(offered.len(), 1);
    let picked = PreparedNumericalRealization::from_property(
        &offered[0].realization_properties[0],
        &mut ExactNumericWork::new(WORK),
    )
    .unwrap();
    assert_eq!(picked.admitted_limb_work(), spent);
    assert_eq!(picked.spent_limb_work(), spent);
    let error = offers(
        &request,
        &demand_for(NumericalRepresentationDemand::Binary64, spent - 1, bytes),
    )
    .unwrap_err();
    assert!(error.contains("WorkLimit"), "{error}");
    assert!(offers(
        &request,
        &demand_for(NumericalRepresentationDemand::Binary64, spent, bytes - 1)
    )
    .unwrap_err()
    .contains("Backing"));
}

#[test]
fn changed_canonical_consumer_policy_cannot_reuse_the_prior_selected_receipt() {
    let tolerance = "0.000000000000001";
    let ordinary = placement_for(tolerance);
    assert_eq!(ordinary.implementation_id.as_str(), FLOAT);
    let exact = placement_for_policy(tolerance, ",numerical-demand=precision-only(exact(empty))");
    assert_eq!(exact.implementation_id.as_str(), EXACT);
    let stronger = exact
        .configuration
        .iter()
        .find(|e| e.key == NUMERICAL_DEMAND_KEY)
        .unwrap()
        .clone();
    let mut changed = ordinary;
    *changed
        .configuration
        .iter_mut()
        .find(|e| e.key == NUMERICAL_DEMAND_KEY)
        .unwrap() = stronger;
    let why = admitted(&changed)
        .map(|_| ())
        .expect_err("changed explicit policy must refuse its old actual error");
    assert!(why.contains("ToleranceExceeded"), "{why}");
    assert!(budget(&changed).is_err());
}

#[test]
fn actual_resealed_consuming_fore_cannot_admit_old_numeric_result() {
    use crate::host_execution::scalar_tape_fixture::{NoTimer, Outputs};
    let ordinary="plot main {\n value: math/realize(request={value:0.3,maximum-error:0.000000000000001})\n show: face/numerical-result(\"Display\")\n value.result >> show.input\n}.\n";
    let strict = ordinary.replace(
        "face/numerical-result(\"Display\")",
        "face/numerical-result(label=\"Display\",numerical-demand=precision-only(exact(empty)))",
    );
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let expand = |source: &str| {
        let document = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(source),
            &startup,
        )
        .unwrap();
        conduit_plot::expand_canonical_plot(&document, "main", &profiles).unwrap()
    };
    let plot = expand(ordinary);
    let strict = expand(&strict);
    let mut host = crate::StdHost::new();
    host.prepare_numerical_realizations(&plot).unwrap();
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&plot, &hosts).unwrap();
    let plan = conduit_planner::plan_expanded_canonical(
        &plot,
        &hosts,
        &choices,
        &[BaseImplementationId::from("conduit.base/local@1")],
    )
    .unwrap();
    let mut fragment = plan.fragments[0].clone();
    let producer = fragment
        .placements
        .iter()
        .find(|g| g.kind_id.as_str() == NUMERICAL_REALIZE_KIND)
        .unwrap();
    assert_eq!(producer.implementation_id.as_str(), FLOAT);
    let face = fragment
        .placements
        .iter_mut()
        .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_FACE_KIND)
        .unwrap();
    let checked = strict
        .gears
        .iter()
        .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_FACE_KIND)
        .unwrap();
    face.configuration.clone_from(&checked.configuration);
    let plan = seal_plan_with_completion(
        PlotIdentity {
            source_document_id: plan.source_document_id,
            checked_plot_id: plan.checked_plot_id,
            expanded_plot_id: plan.expanded_plot_id,
        },
        plan.completion_policy,
        vec![fragment],
    );
    assert!(verify_plan(&plan));
    let mut outputs = Outputs(Vec::new());
    let mut output = Vec::new();
    // Std writes the operator's proposed Plan report before attempting reservation.
    // A refusal may produce that report, but never a Play, Sign or Fore payload.
    let mut expected_report = Vec::new();
    crate::write_operator_report(
        &mut expected_report,
        host.advertisement(),
        &plan.fragments[0].plan_id,
        &plan.fragments[0],
    )
    .unwrap();
    let next_play = host.next_kernel_play_sequence;
    let error = host
        .run_external_plot_to(
            plan.fragments[0].clone(),
            &[],
            &mut outputs,
            &mut output,
            &mut NoTimer,
        )
        .expect_err("original offer cannot meet the changed consuming Fore");
    assert!(error.contains("ToleranceExceeded"), "{error}");
    assert!(outputs.0.is_empty());
    assert_eq!(output, expected_report);
    assert_eq!(host.next_kernel_play_sequence, next_play);
}

#[test]
fn repeated_closed_consumer_demand_reuses_only_immutable_certification_with_fresh_plays() {
    use crate::host_execution::scalar_tape_fixture::NoTimer;
    let ordinary="plot main {\n value: math/realize(request={value:0.3,maximum-error:1})\n show: face/numerical-result(label=\"Display\",numerical-demand=precision-only(absolute(0.000000000000001)))\n value.result >> show.input\n}.\n";
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let expand = |source: &str| {
        let doc = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(source),
            &startup,
        )
        .unwrap();
        conduit_plot::expand_canonical_plot(&doc, "main", &profiles).unwrap()
    };
    let plot = expand(ordinary);
    let mut host = crate::StdHost::new();
    host.prepare_numerical_realizations(&plot).unwrap();
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&plot, &hosts).unwrap();
    let plan = conduit_planner::plan_expanded_canonical(
        &plot,
        &hosts,
        &choices,
        &[BaseImplementationId::from("conduit.base/local@1")],
    )
    .unwrap();
    let part = &plan.fragments[0];
    assert!(super::super::closed_numerical_scope::ClosedNumericalScope::eligible(part));
    // Exact process-independent current-thread CPU clock where supported.
    #[cfg(unix)]
    fn cpu() -> std::time::Duration {
        let mut ts = std::mem::MaybeUninit::<libc::timespec>::uninit();
        // SAFETY: clock_gettime fills the valid aligned timespec on success.
        assert_eq!(
            unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, ts.as_mut_ptr()) },
            0
        );
        let ts = unsafe { ts.assume_init() };
        std::time::Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
    }
    #[cfg(unix)]
    let cpu_start = cpu();
    let before = certification_calls();
    let start = std::time::Instant::now();
    let first = host
        .run_fragment_to(part.clone(), &mut Vec::new(), &mut NoTimer)
        .unwrap();
    let cold = start.elapsed();
    #[cfg(unix)]
    let cold_cpu = cpu() - cpu_start;
    let after_cold = certification_calls();
    #[cfg(unix)]
    let cpu_start = cpu();
    let start = std::time::Instant::now();
    let second = host
        .run_fragment_to(part.clone(), &mut Vec::new(), &mut NoTimer)
        .unwrap();
    let warm = start.elapsed();
    #[cfg(unix)]
    let warm_cpu = cpu() - cpu_start;
    #[cfg(unix)]
    eprintln!("closed numerical measured thread CPU cold={cold_cpu:?} warm={warm_cpu:?}");
    let after_warm = certification_calls();
    assert_eq!(after_cold, std::array::from_fn(|i| before[i] + 1));
    assert_eq!(after_warm, after_cold);
    let first_kernel = first.kernel.as_ref().unwrap();
    let second_kernel = second.kernel.as_ref().unwrap();
    assert_ne!(first_kernel.active_play_id, second_kernel.active_play_id);
    assert_eq!(first_kernel.post_play_start_allocations, 0);
    assert_eq!(second_kernel.post_play_start_allocations, 0);
    let output = |r: &crate::StdRunReport| {
        r.observations
            .iter()
            .filter_map(|o| match &o.kind {
                ObservationKind::ValuePresented { value, .. } => Some(value.encoded.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(output(&first).len(), 1);
    assert_eq!(output(&first), output(&second));
    eprintln!("closed numerical cold={cold:?} warm={warm:?} actual certificate boundary calls cold={:?} warm={:?}", std::array::from_fn::<_,4,_>(|i|after_cold[i]-before[i]),std::array::from_fn::<_,4,_>(|i|after_warm[i]-after_cold[i]));
    // A changed but resealed Source/config/witness cannot be served from prior slot.
    let mut altered = part.clone();
    let g = altered
        .placements
        .iter_mut()
        .find(|g| g.kind_id.as_str() == NUMERICAL_REALIZE_KIND)
        .unwrap();
    g.realization_properties.clear();
    let altered = seal_plan_with_completion(
        PlotIdentity {
            source_document_id: plan.source_document_id.clone(),
            checked_plot_id: plan.checked_plot_id.clone(),
            expanded_plot_id: plan.expanded_plot_id.clone(),
        },
        plan.completion_policy,
        vec![altered],
    );
    assert!(verify_plan(&altered));
    let checkpoint = host.next_kernel_play_sequence;
    assert!(host
        .run_fragment_to(altered.fragments[0].clone(), &mut Vec::new(), &mut NoTimer)
        .is_err());
    assert_eq!(host.next_kernel_play_sequence, checkpoint);
    let changed = expand(&ordinary.replace("value:0.3", "value:0.4"));
    host.prepare_numerical_realizations(&changed).unwrap();
    assert_ne!(host.advertisement().offer_generation, part.offer_generation);
    assert!(host
        .run_fragment_to(part.clone(), &mut Vec::new(), &mut NoTimer)
        .is_err());
    assert_eq!(host.next_kernel_play_sequence, checkpoint);
    // Closed declared source cannot claim out-of-range certified represented output.
    let range="explicit({precision:inherited(empty),range:represented({lower:2,upper:3}),representation:any(empty),rounding:any(empty),overflow:refuse(empty),reproducibility:canonical-certificate-replay(empty),budget:{work:100000000,backing:2000000}})";
    let outside = expand(&ordinary.replace("precision-only(absolute(0.000000000000001))", range));
    assert!(host.prepare_numerical_realizations(&outside).is_err());
    assert_eq!(host.next_kernel_play_sequence, checkpoint);
}

#[test]
fn independent_consumer_physical_receipts_reuse_warmly_and_reject_crossed_cords() {
    use crate::host_execution::scalar_tape_fixture::NoTimer;
    let policy = |precision: &str, family: &str| {
        format!("explicit({{precision:{precision},range:unrestricted(empty),representation:{family}(empty),rounding:any(empty),overflow:refuse(empty),reproducibility:canonical-certificate-replay(empty),budget:{{work:100000000,backing:2000000}}}})")
    };
    let source=format!("plot main {{\n value: math/realize(request={{value:0.3,maximum-error:1}})\n first: face/numerical-result(label=\"Exact\",numerical-demand={})\n second: face/numerical-result(label=\"IEEE\",numerical-demand={})\n value.result >> first.input\n value.result >> second.input\n}}.\n",policy("exact(empty)","exact_rational"),policy("absolute(0.000000000000001)","binary64"));
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let expand = |source: &str| {
        let doc = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(source),
            &startup,
        )
        .unwrap();
        conduit_plot::expand_canonical_plot(&doc, "main", &profiles).unwrap()
    };
    let plot = expand(&source);
    let mut host = crate::StdHost::new();
    host.prepare_numerical_realizations(&plot).unwrap();
    // Legacy explicit shared choice remains independently refused; the ordinary
    // local Plan must use distinct per-Cord realization selection instead.
    let shared =
        conduit_planner::default_expanded_placements(&plot, &[host.advertisement().clone()])
            .unwrap_err();
    assert!(shared.to_string().contains("IncompatibleRepresentation"));
    let plan = host.plan_expanded_local(&plot).unwrap();
    assert!(verify_plan(&plan));
    let part = &plan.fragments[0];
    assert_eq!(part.placements.len(), 4);
    assert!(super::super::closed_numerical_scope::ClosedNumericalScope::eligible(part));
    let before = certification_calls();
    let t = std::time::Instant::now();
    let first = host
        .run_fragment_to(part.clone(), &mut Vec::new(), &mut NoTimer)
        .unwrap();
    let cold = t.elapsed();
    let after = certification_calls();
    let t = std::time::Instant::now();
    let second = host
        .run_fragment_to(part.clone(), &mut Vec::new(), &mut NoTimer)
        .unwrap();
    let warm = t.elapsed();
    let subsequent = certification_calls();
    // The first three are actual producer certificate boundaries per physical
    // placement, the fourth the one joint routed validation call, which has
    // two independent selected certificate groups. No warm replay.
    assert_eq!(
        after,
        [before[0] + 2, before[1] + 2, before[2] + 2, before[3] + 1]
    );
    assert_eq!(subsequent, after);
    eprintln!("independent physical numerical receipt cold={cold:?} warm={warm:?}, actual producer proof calls 2 each, joint route verifier call 1, warm all zero");
    let values = |r: &crate::StdRunReport| {
        let mut values = r
            .observations
            .iter()
            .filter_map(|o| match &o.kind {
                ObservationKind::ValuePresented { label, value } => {
                    Some((label.as_str().to_string(), value.encoded.clone()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        values.sort_by(|a, b| a.0.cmp(&b.0));
        values
    };
    assert_eq!(values(&first).len(), 2);
    assert_eq!(values(&first), values(&second));
    assert_ne!(
        first.kernel.as_ref().unwrap().active_play_id,
        second.kernel.as_ref().unwrap().active_play_id
    );
    assert_eq!(first.kernel.unwrap().post_play_start_allocations, 0);
    assert_eq!(second.kernel.unwrap().post_play_start_allocations, 0);
    let mut crossed = part.clone();
    let original = crossed.connections[0].source_placement_id.clone();
    crossed.connections[0].source_placement_id = crossed.connections[1].source_placement_id.clone();
    crossed.connections[1].source_placement_id = original;
    crossed.startup_dependencies = crossed
        .connections
        .iter()
        .map(|c| StartupDependency {
            prerequisite_placement_id: c.sink_placement_id.clone(),
            dependent_placement_id: c.source_placement_id.clone(),
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut sink_order = crossed
        .connections
        .iter()
        .map(|c| c.sink_placement_id.clone())
        .collect::<Vec<_>>();
    sink_order.sort();
    let mut producer_order = crossed
        .connections
        .iter()
        .map(|c| c.source_placement_id.clone())
        .collect::<Vec<_>>();
    producer_order.sort();
    crossed.startup_order = sink_order.into_iter().chain(producer_order).collect();
    let altered = seal_plan_with_completion(
        PlotIdentity {
            source_document_id: plan.source_document_id.clone(),
            checked_plot_id: plan.checked_plot_id.clone(),
            expanded_plot_id: plan.expanded_plot_id.clone(),
        },
        plan.completion_policy,
        vec![crossed],
    );
    assert!(verify_plan(&altered));
    let next = host.next_kernel_play_sequence;
    let error = host
        .run_fragment_to(altered.fragments[0].clone(), &mut Vec::new(), &mut NoTimer)
        .unwrap_err();
    assert!(
        error.contains("Algorithm") || error.contains("ToleranceExceeded"),
        "{error}"
    );
    assert_eq!(host.next_kernel_play_sequence, next);
    let changed = expand(&source.replace("value:0.3", "value:0.4"));
    host.prepare_numerical_realizations(&changed).unwrap();
    assert_ne!(host.advertisement().offer_generation, part.offer_generation);
    assert!(host
        .run_fragment_to(part.clone(), &mut Vec::new(), &mut NoTimer)
        .is_err());
    assert_eq!(host.next_kernel_play_sequence, next);
}

/// Actual matched observations, not calibrated forecasts or a timing gate.
/// Explicit selected shared offers are controls only; the ordinary default
/// remains independently checked and is not represented as a cost decision.
#[cfg(unix)]
#[test]
#[ignore = "matched settled local numerical cost observation; run alone"]
fn observe_matched_shared_closed_numerical_costs() {
    use crate::{KernelTimingPhase, RunControl, TimerAdapter};
    use std::time::{Duration, Instant};
    fn cpu_ns() -> u128 {
        let mut ts = std::mem::MaybeUninit::<libc::timespec>::uninit();
        // SAFETY: the valid aligned output is initialized on successful call.
        assert_eq!(
            unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, ts.as_mut_ptr()) },
            0
        );
        let ts = unsafe { ts.assume_init() };
        (ts.tv_sec as u128) * 1_000_000_000 + ts.tv_nsec as u128
    }
    #[derive(Default)]
    struct Probe {
        phases: [Option<u128>; 3],
    }
    impl TimerAdapter for Probe {
        fn wait(&mut self, _: Duration) {
            panic!("closed numerical Source has no timer effect")
        }
        fn observe_kernel_phase(&mut self, phase: KernelTimingPhase) {
            let ix = match phase {
                KernelTimingPhase::PreparationStarted => 0,
                KernelTimingPhase::PlayStarted => 1,
                KernelTimingPhase::PlayFinished => 2,
            };
            assert!(self.phases[ix].replace(cpu_ns()).is_none());
        }
    }
    // Test-probe captures both real routed Values; matching explicit budget
    // and same current Host are used for every physical variant.
    const ROUTE_BUDGET: usize = 67_108_864;
    let measure = |host: &mut crate::StdHost,
                   plan: &Plan,
                   condition: &str,
                   workload: &str,
                   algorithm: &str,
                   round: usize,
                   sample: usize| {
        let fragment = &plan.fragments[0];
        let control =
            RunControl::default().with_routed_value_budget(plan.plan_id.clone(), ROUTE_BUDGET);
        let before = certification_calls();
        let mut probe = Probe::default();
        let start = cpu_ns();
        let wall = Instant::now();
        let report = host
            .run_fragment_controlled_to(fragment.clone(), &mut Vec::new(), &mut probe, &control)
            .unwrap();
        let finish = cpu_ns();
        let elapsed = wall.elapsed().as_nanos();
        let after = certification_calls();
        let kernel = report.kernel.as_ref().unwrap();
        assert_eq!(kernel.post_play_start_allocations, 0);
        assert!(kernel
            .routed_values
            .as_ref()
            .unwrap()
            .retention_gap()
            .is_none());
        let routes = kernel.correlated_routes(fragment).unwrap();
        assert_eq!(routes.len(), 2);
        let [Some(prep), Some(play), Some(end)] = probe.phases else {
            panic!("actual installed phase markers")
        };
        let counts = std::array::from_fn::<_, 4, _>(|i| after[i] - before[i]);
        if condition == "warm" {
            assert_eq!(counts, [0; 4]);
        } else if workload == "nonmatched-split" {
            assert_eq!(counts, [2, 2, 2, 1]);
        } else {
            assert_eq!(counts, [1, 1, 1, 1]);
        }
        println!(
            "NUMERIC_COST_SAMPLE={}",
            serde_json::json!({"workload":workload,"algorithm":algorithm,"round":round,"sample":sample,"condition":condition,"source":plan.source_document_id.as_str(),"checked":plan.checked_plot_id.as_str(),"expanded":plan.expanded_plot_id.as_str(),"plan":plan.plan_id.as_str(),"host":fragment.host_id.as_str(),"boot":fragment.boot_id.as_str(),"generation":fragment.offer_generation.0,"play":kernel.active_play_id.as_str(),"thread_cpu_ns_total":finish-start,"wall_ns":elapsed,"thread_cpu_ns_preparation_before_kernel":prep-start,"thread_cpu_ns_kernel_setup":play-prep,"thread_cpu_ns_play":end-play,"thread_cpu_ns_retire":finish-end,"certificate_boundary_calls":counts,"routed_payload_bytes":routes.iter().map(|r|r.value.bytes.len()).sum::<usize>(),"routed_values":routes.len(),"capture_budget_bytes":ROUTE_BUDGET,"kernel_value_capacity_before":[kernel.value_allocation_capacity_before.0,kernel.value_allocation_capacity_before.1],"kernel_value_capacity_after":[kernel.value_allocation_capacity_after.0,kernel.value_allocation_capacity_after.1],"queue_capacity_bytes":fragment.connections.iter().map(|c|u64::from(c.byte_capacity)).sum::<u64>(),"post_play_start_allocations":kernel.post_play_start_allocations})
        );
    };
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let expand = |source: &str| {
        let checked = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(source),
            &startup,
        )
        .unwrap();
        conduit_plot::expand_canonical_plot(&checked, "main", &profiles).unwrap()
    };
    for (workload, literal) in [
        ("tenths", "0.3"),
        (
            "long-rational",
            "0.12345678901234567890123456789012345678901234567890123456789",
        ),
    ] {
        let source=format!("plot main {{\n value: math/realize(request={{value:{literal},maximum-error:1}})\n first: face/numerical-result(label=\"A\",numerical-demand=precision-only(absolute(1)))\n second: face/numerical-result(label=\"B\",numerical-demand=precision-only(absolute(1)))\n value.result >> first.input\n value.result >> second.input\n}}.\n");
        let a = cpu_ns();
        let plot = expand(&source);
        let source_cpu = cpu_ns() - a;
        let mut host = crate::StdHost::new();
        let a = cpu_ns();
        host.prepare_numerical_realizations(&plot).unwrap();
        let offer_cpu = cpu_ns() - a;
        assert_eq!(plot.gears.len(), 3);
        let hosts = [host.advertisement().clone()];
        let defaults = conduit_planner::default_expanded_placements(&plot, &hosts).unwrap();
        let producer = plot
            .gears
            .iter()
            .find(|g| g.kind_id.as_str() == NUMERICAL_REALIZE_KIND)
            .unwrap();
        let default_offer = defaults.by_gear[&producer.gear_id].capability_id.clone();
        let mut plans = Vec::new();
        for (name, id) in [
            ("exact", EXACT),
            ("outward-i64", INTEGER),
            ("binary64", FLOAT),
        ] {
            let offer = hosts[0]
                .capabilities
                .iter()
                .find(|o| o.implementation.implementation_id.as_str() == id)
                .expect("same source all strategies genuinely offered");
            let cert = PreparedNumericalRealization::from_property(
                &offer.realization_properties[0],
                &mut ExactNumericWork::new(WORK),
            )
            .unwrap();
            let canonical = conduit_semantic_catalog::numerical_result_value(&cert)
                .unwrap()
                .canonical_bytes()
                .unwrap();
            let mut choices = defaults.clone();
            choices
                .by_gear
                .get_mut(&producer.gear_id)
                .unwrap()
                .capability_id = offer.capability_id.clone();
            let a = cpu_ns();
            let plan = conduit_planner::plan_expanded_canonical(
                &plot,
                &hosts,
                &choices,
                &[BaseImplementationId::from("conduit.base/local@1")],
            )
            .unwrap();
            let plan_cpu = cpu_ns() - a;
            assert_eq!(plan.fragments[0].placements.len(), 3);
            println!(
                "NUMERIC_COST_PLAN={}",
                serde_json::json!({"workload":workload,"algorithm":name,"source":plan.source_document_id.as_str(),"plan":plan.plan_id.as_str(),"capability":offer.capability_id.as_str(),"default_selected":offer.capability_id==default_offer,"shared_source_check_cpu_ns":source_cpu,"shared_offer_batch_cpu_ns":offer_cpu,"forced_plan_cpu_ns":plan_cpu,"admitted_work":cert.admitted_limb_work(),"actual_certificate_limb_work":cert.spent_limb_work(),"certificate_retained_payload_bytes":cert.retained_payload_bytes(),"certificate_encoded_bytes":offer.realization_properties[0].canonical_value().len(),"frozen_result_bytes":canonical.len()})
            );
            plans.push((name, plan));
        }
        // Interleave cold entries, then repeat the exact same admitted Plan
        // three warm executions. Scope changes force the preceding cold entry
        // to retire; no artificial cold toggle, cache override, or new Host.
        for round in 0..3 {
            for offset in 0..3 {
                let (name, plan) = &plans[(round + offset) % 3];
                measure(&mut host, plan, "cold", workload, name, round, 0);
                for sample in 1..=3 {
                    measure(&mut host, plan, "warm", workload, name, round, sample);
                }
            }
        }
    }
    // Nonmatched separate actual split path: same authored mathematical
    // denotation as tenths, but deliberately different checked constraints.
    // Do not compute a causal speed ratio against the matched shared controls.
    let policy = |precision: &str, family: &str| {
        format!("explicit({{precision:{precision},range:unrestricted(empty),representation:{family}(empty),rounding:any(empty),overflow:refuse(empty),reproducibility:canonical-certificate-replay(empty),budget:{{work:100000000,backing:2000000}}}})")
    };
    let source=format!("plot main {{\n value: math/realize(request={{value:0.3,maximum-error:1}})\n first: face/numerical-result(label=\"A\",numerical-demand={})\n second: face/numerical-result(label=\"B\",numerical-demand={})\n value.result >> first.input\n value.result >> second.input\n}}.\n",policy("exact(empty)","exact_rational"),policy("absolute(0.000000000000001)","binary64"));
    let a = cpu_ns();
    let plot = expand(&source);
    let source_cpu = cpu_ns() - a;
    let mut host = crate::StdHost::new();
    let a = cpu_ns();
    host.prepare_numerical_realizations(&plot).unwrap();
    let offer_cpu = cpu_ns() - a;
    let a = cpu_ns();
    let plan = host.plan_expanded_local(&plot).unwrap();
    let plan_cpu = cpu_ns() - a;
    assert_eq!(plan.fragments[0].placements.len(), 4);
    let mut retained = 0;
    let mut work = 0;
    let mut encoded = 0;
    let mut bytes = 0;
    for g in plan.fragments[0]
        .placements
        .iter()
        .filter(|g| g.kind_id.as_str() == NUMERICAL_REALIZE_KIND)
    {
        let cert = PreparedNumericalRealization::from_property(
            &g.realization_properties[0],
            &mut ExactNumericWork::new(WORK),
        )
        .unwrap();
        retained += cert.retained_payload_bytes();
        work += cert.spent_limb_work();
        encoded += g.realization_properties[0].canonical_value().len();
        bytes += conduit_semantic_catalog::numerical_result_value(&cert)
            .unwrap()
            .canonical_bytes()
            .unwrap()
            .len();
    }
    println!(
        "NUMERIC_COST_PLAN={}",
        serde_json::json!({"workload":"nonmatched-split","algorithm":"exact+binary64","source":plan.source_document_id.as_str(),"plan":plan.plan_id.as_str(),"source_check_cpu_ns":source_cpu,"offer_batch_cpu_ns":offer_cpu,"plan_cpu_ns":plan_cpu,"actual_certificate_limb_work":work,"certificate_retained_payload_bytes":retained,"certificate_encoded_bytes":encoded,"frozen_result_bytes":bytes})
    );
    measure(
        &mut host,
        &plan,
        "cold",
        "nonmatched-split",
        "exact+binary64",
        0,
        0,
    );
    for sample in 1..=3 {
        measure(
            &mut host,
            &plan,
            "warm",
            "nonmatched-split",
            "exact+binary64",
            0,
            sample,
        );
    }
}
