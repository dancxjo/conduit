use super::*;

/// Actual matched observations, not calibrated forecasts or a timing gate.
/// Explicit selected shared offers are controls only; the ordinary default
/// remains independently checked and is not represented as a cost decision.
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
        let correlation_start = cpu_ns();
        let routes = kernel.correlated_routes(fragment).unwrap();
        let correlation_ns = cpu_ns() - correlation_start;
        // Audit outside the timing boundary. Bind actual bytes to their own
        // Cord and certificate, including the deliberately unmatched split.
        let mut payloads = std::collections::BTreeMap::new();
        for route in &routes {
            let crate::StdRouteTarget::Cord(cord) = &route.target else {
                panic!("expected direct closed Cord")
            };
            let selected = fragment
                .placements
                .iter()
                .find(|g| g.placement_id == cord.source_placement_id)
                .unwrap();
            let cert = PreparedNumericalRealization::from_property(
                &selected.realization_properties[0],
                &mut ExactNumericWork::new(WORK),
            )
            .unwrap();
            let expected = conduit_semantic_catalog::numerical_result_value(&cert)
                .unwrap()
                .canonical_bytes()
                .unwrap();
            assert_eq!(route.value.bytes, expected.as_slice());
            assert!(payloads
                .insert(
                    cord.connection_id.as_str(),
                    hex(&semantic_digest(
                        "numeric/observed-cord@1",
                        route.value.bytes
                    ))
                )
                .is_none());
        }
        assert_eq!(payloads.len(), fragment.connections.len());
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
            serde_json::json!({"workload":workload,"algorithm":algorithm,"round":round,"sample":sample,"condition":condition,"source":plan.source_document_id.as_str(),"checked":plan.checked_plot_id.as_str(),"expanded":plan.expanded_plot_id.as_str(),"plan":plan.plan_id.as_str(),"host":fragment.host_id.as_str(),"boot":fragment.boot_id.as_str(),"generation":fragment.offer_generation.0,"play":kernel.active_play_id.as_str(),"thread_cpu_ns_total":finish-start,"route_correlation_cpu_ns":correlation_ns,"payload_digests":payloads,"kernel_events":kernel.kernel_events,"wall_ns":elapsed,"thread_cpu_ns_preparation_before_kernel":prep-start,"thread_cpu_ns_kernel_setup":play-prep,"thread_cpu_ns_play":end-play,"thread_cpu_ns_retire":finish-end,"certificate_boundary_calls":counts,"routed_payload_bytes":routes.iter().map(|r|r.value.bytes.len()).sum::<usize>(),"routed_values":routes.len(),"capture_budget_bytes":ROUTE_BUDGET,"kernel_value_capacity_before":[kernel.value_allocation_capacity_before.0,kernel.value_allocation_capacity_before.1],"kernel_value_capacity_after":[kernel.value_allocation_capacity_after.0,kernel.value_allocation_capacity_after.1],"queue_capacity_bytes":fragment.connections.iter().map(|c|u64::from(c.byte_capacity)).sum::<u64>(),"post_play_start_allocations":kernel.post_play_start_allocations})
        );
    };
    let catalog_start = cpu_ns();
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    println!("NUMERIC_COST_CATALOG_NS={}", cpu_ns() - catalog_start);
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
        let host_start = cpu_ns();
        let mut host = crate::StdHost::new();
        let host_ns = cpu_ns() - host_start;
        let a = cpu_ns();
        host.prepare_numerical_realizations(&plot).unwrap();
        let offer_cpu = cpu_ns() - a;
        assert_eq!(plot.gears.len(), 3);
        let default_start = cpu_ns();
        let hosts = [host.advertisement().clone()];
        let defaults = conduit_planner::default_expanded_placements(&plot, &hosts).unwrap();
        let default_ns = cpu_ns() - default_start;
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
                serde_json::json!({"workload":workload,"algorithm":name,"source":plan.source_document_id.as_str(),"plan":plan.plan_id.as_str(),"capability":offer.capability_id.as_str(),"default_selected":offer.capability_id==default_offer,"shared_source_check_cpu_ns":source_cpu,"host_setup_cpu_ns":host_ns,"default_placement_cpu_ns":default_ns,"shared_offer_batch_cpu_ns":offer_cpu,"forced_plan_cpu_ns":plan_cpu,"admitted_work":cert.admitted_limb_work(),"actual_certificate_limb_work":cert.spent_limb_work(),"certificate_retained_payload_bytes":cert.retained_payload_bytes(),"certificate_encoded_bytes":offer.realization_properties[0].canonical_value().len(),"frozen_result_bytes":canonical.len()})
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
