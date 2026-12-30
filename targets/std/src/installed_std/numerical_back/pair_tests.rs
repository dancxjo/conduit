use super::*;
use conduit_planner::NumericalBatchCost;
use conduit_plot::ExpandedCanonicalPlot;

const EXACT_DEMAND: &str = "precision-only(exact(empty))";
const LOOSE: &str = "precision-only(absolute(1))";

fn authored(value: &str, first: &str, second: &str) -> (String, ExpandedCanonicalPlot) {
    let source = format!("plot main {{\n value: math/realize(request={{value:{value},maximum-error:1}})\n first: face/numerical-result(label=\"A\",numerical-demand={first})\n second: face/numerical-result(label=\"B\",numerical-demand={second})\n value.result >> first.input\n value.result >> second.input\n}}.\n");
    let source = if first.is_empty() {
        source.replacen(",numerical-demand=)", ")", 1)
    } else {
        source
    };
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&source),
        &startup,
    )
    .unwrap();
    (
        source,
        conduit_plot::expand_canonical_plot(&checked, "main", &profiles).unwrap(),
    )
}

fn strategies(plan: &Plan) -> Vec<&str> {
    let f = &plan.fragments[0];
    f.connections
        .iter()
        .map(|cord| {
            f.placements
                .iter()
                .find(|g| g.placement_id == cord.source_placement_id)
                .unwrap()
                .implementation_id
                .as_str()
        })
        .collect()
}

fn demand(family: &str, precision: &str, backing: usize) -> String {
    format!("explicit({{precision:{precision},range:represented({{lower:0,upper:1}}),representation:{family}(empty),rounding:any(empty),overflow:refuse(empty),reproducibility:canonical-certificate-replay(empty),budget:{{work:100000000,backing:{backing}}}}})")
}

#[test]
fn pair_filters_before_ranking_and_refuses_unmatched_evidence() {
    let mut host = crate::StdHost::new();
    let (_, plot) = authored("0.3", EXACT_DEMAND, LOOSE);
    let comparison = host.prepare_numerical_comparison(&plot).unwrap();
    assert!(
        comparison.failed_plans().is_empty(),
        "{:?}",
        comparison.failed_plans()
    );
    assert_eq!(comparison.plans().len(), 3);
    assert_eq!(
        comparison
            .exclusions()
            .values()
            .map(Vec::len)
            .sum::<usize>(),
        2
    );
    for (_, reason) in comparison.exclusions().values().flatten() {
        assert_eq!(*reason, NumericalRealizationRefusal::ToleranceExceeded);
    }
    for plan in comparison.plans() {
        assert!(verify_plan(plan));
        assert_eq!(plan.source_document_id, plot.source_document_id);
        assert_eq!(plan.checked_plot_id, plot.checked_plot_id);
        assert_eq!(plan.expanded_plot_id, plot.expanded_plot_id);
        let f = &plan.fragments[0];
        let verified = conduit_planner::validate_numerical_consumer_fragment(f).unwrap();
        assert_eq!(verified.len(), 2);
        for id in ["main/first", "main/second"] {
            let witness = verified.iter().find(|w| w.consumer.as_str() == id).unwrap();
            assert_eq!(witness.producer.as_str(), "main/value");
            let producer = f
                .placements
                .iter()
                .find(|g| g.placement_id == witness.producer_placement)
                .unwrap();
            if id == "main/first" {
                assert_eq!(producer.implementation_id.as_str(), EXACT);
                assert_eq!(witness.certified_error, ExactRational::ZERO);
            }
        }
    }
    // Synthetic ordering controls only. Never contribute to the observation.
    let mut costs = comparison
        .plans()
        .iter()
        .map(|plan| NumericalBatchCost {
            plan: plan.plan_id.clone(),
            preparation_ns: 10,
            plays: (0..4)
                .map(|sequence| {
                    let f = &plan.fragments[0];
                    (
                        bind_active_play(&plan.plan_id, &f.host_id, &f.boot_id, sequence),
                        if strategies(plan).contains(&INTEGER) {
                            2
                        } else {
                            20
                        },
                    )
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    assert!(strategies(comparison.select(&costs).unwrap()).contains(&INTEGER));
    assert!(comparison.select(&costs[1..]).is_none());
    costs[0].plays.swap(0, 1);
    assert!(comparison.select(&costs).is_none());
    costs[0].plays.swap(0, 1);
    costs[0].plays.pop();
    assert!(comparison.select(&costs).is_none());
    costs[0] = costs[1].clone();
    assert!(comparison.select(&costs).is_none());

    let (_, tight) = authored(
        "0.3",
        EXACT_DEMAND,
        "precision-only(absolute(0.000000000000000012))",
    );
    let tighter = host.prepare_numerical_comparison(&tight).unwrap();
    assert_eq!(tighter.plans().len(), 2);
    assert!(tighter
        .plans()
        .iter()
        .all(|p| !strategies(p).contains(&INTEGER)));
    assert!(tighter.select(&costs[1..]).is_none());
    let (_, defaulted) = authored("0.3", "", "precision-only(absolute(1))");
    let inherited = host.prepare_numerical_comparison(&defaulted).unwrap();
    assert_eq!(inherited.plans().len(), 9);
    assert!(inherited.exclusions().values().all(Vec::is_empty));
    for (value, policy, reason) in [
        (
            "0.3",
            demand("binary64", "absolute(0.000000000000000011)", 2000000),
            "ToleranceExceeded",
        ),
        ("0.3", demand("any", "absolute(1)", 1), "Backing"),
        (
            "0.3",
            demand("outward_i64", "absolute(1)", 2000000).replace("upper:1", "upper:0.5"),
            "Range",
        ),
        (
            "1000000000000000000000000000000",
            demand("outward_i64", "absolute(1)", 2000000)
                .replace("represented({lower:0,upper:1})", "unrestricted(empty)"),
            "OutOfRange",
        ),
    ] {
        let (_, invalid) = authored(value, EXACT_DEMAND, &policy);
        let before = host.advertisement().clone();
        let Err(error) = host.prepare_numerical_comparison(&invalid) else {
            panic!("expected refusal")
        };
        println!("PAIR_REFUSAL={error}");
        assert!(error.contains(reason), "{error}");
        assert_eq!(&before, host.advertisement());
    }
}

fn execute(host: &mut crate::StdHost, plan: &Plan, warm: bool) -> (ActivePlayIdentity, u64) {
    let fragment = &plan.fragments[0];
    let control =
        crate::RunControl::default().with_routed_value_budget(plan.plan_id.clone(), 67_108_864);
    let before = certification_calls();
    let start = std::time::Instant::now();
    let report = host
        .run_fragment_controlled_to(
            fragment.clone(),
            &mut Vec::new(),
            &mut crate::ThreadTimer,
            &control,
        )
        .unwrap();
    let kernel = report.kernel.as_ref().unwrap();
    let routes = kernel.correlated_routes(fragment).unwrap();
    let ns = u64::try_from(start.elapsed().as_nanos()).unwrap();
    let after = certification_calls();
    let calls = std::array::from_fn::<_, 4, _>(|i| after[i] - before[i]);
    if warm {
        assert_eq!(calls, [0; 4]);
    } else {
        let n = fragment.placements.len() - 2;
        assert_eq!(calls, [n as u64, n as u64, n as u64, 1]);
    }
    assert_eq!(kernel.post_play_start_allocations, 0);
    assert!(kernel
        .routed_values
        .as_ref()
        .unwrap()
        .retention_gap()
        .is_none());
    assert_eq!(routes.len(), 2);
    let mut values = std::collections::BTreeMap::new();
    for route in routes {
        let crate::StdRouteTarget::Cord(cord) = &route.target else {
            panic!("direct Cord required")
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
        let mut work = ExactNumericWork::new(WORK);
        assert_eq!(
            cert.source(),
            &MathematicalValue::parse_literal("0.3", &mut work).unwrap()
        );
        let error = match selected.implementation_id.as_str() {
            EXACT => ExactRational::ZERO,
            INTEGER => ExactRational::ratio(7, 10, &mut work).unwrap(),
            FLOAT => ExactRational::ratio(1, 90071992547409920, &mut work).unwrap(),
            _ => panic!("unexpected realization"),
        };
        assert_eq!(cert.maximum_error(), error);
        let sink = fragment
            .placements
            .iter()
            .find(|g| g.placement_id == cord.sink_placement_id)
            .unwrap();
        let label = match sink.gear_id.as_str() {
            "main/first" => "A",
            "main/second" => "B",
            _ => panic!("unknown Face"),
        };
        assert!(report.observations.iter().any(|o| matches!(&o.kind,ObservationKind::ValuePresented{label:actual,value} if actual.as_str()==label && value.encoded==route.value.bytes)));
        let expected = conduit_semantic_catalog::numerical_result_value(&cert)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        assert_eq!(route.value.bytes, expected.as_slice());
        assert!(values
            .insert(cord.connection_id.as_str(), hex(route.value.bytes))
            .is_none());
    }
    println!(
        "PAIR_PLAY={}",
        serde_json::json!({"plan":plan.plan_id,"play":kernel.active_play,"faces":kernel.face_ids,"ns":ns,"warm":warm,"calls":calls,"capacity":kernel.value_allocation_capacity_after,"values":values})
    );
    (kernel.active_play.clone(), ns)
}

#[test]
#[ignore = "matched local whole-Plan observations, run alone"]
fn observe_pair() {
    use std::time::Instant;
    for (name, first, second, count) in [
        ("mixed", EXACT_DEMAND, LOOSE, 3),
        ("loose", LOOSE, LOOSE, 9),
        ("native", LOOSE, &demand("any", "absolute(1)", 3500), 3),
        (
            "tight",
            EXACT_DEMAND,
            "precision-only(absolute(0.000000000000000012))",
            2,
        ),
        (
            "bounded",
            EXACT_DEMAND,
            &demand("any", "absolute(1)", 3500),
            1,
        ),
    ] {
        let start = Instant::now();
        let (source, plot) = authored("0.3", first, second);
        let mut host = crate::StdHost::new();
        let comparison = host.prepare_numerical_comparison(&plot).unwrap();
        let preparation_ns = u64::try_from(start.elapsed().as_nanos()).unwrap();
        assert!(
            comparison.failed_plans().is_empty(),
            "{:?}",
            comparison.failed_plans()
        );
        let plans = comparison.plans();
        assert_eq!(plans.len(), count);
        if name == "native" {
            assert!(plans.iter().all(|p| strategies(p).contains(&INTEGER)));
            assert!(plans.iter().any(|p| strategies(p) == [INTEGER, INTEGER]));
            assert!(comparison
                .exclusions()
                .values()
                .flatten()
                .all(|(_, why)| *why == NumericalRealizationRefusal::DemandBacking));
        }
        println!(
            "PAIR_SOURCE={}",
            serde_json::json!({"case":name,"source":source,"preparation_ns":preparation_ns,"exclusions":format!("{:?}",comparison.exclusions())})
        );
        for p in plans {
            assert!(verify_plan(p));
            let witnesses =
                conduit_planner::validate_numerical_consumer_fragment(&p.fragments[0]).unwrap();
            assert_eq!(witnesses.len(), 2);
            println!(
                "PAIR_PLAN={}",
                serde_json::json!({"case":name,"strategies":strategies(p),"plan":p,"witnesses":format!("{witnesses:?}")})
            );
        }
        // Rotate the starting position. Switching the sealed Plan retires
        // its receipt. A singleton has just one real cold observation.
        let mut samples = vec![Vec::new(); count];
        let mut previous = None;
        // With exactly two choices a rotated boundary would be a warm hit.
        for round in 0..if count == 2 { 3 } else { count } {
            for offset in 0..count {
                let i = if count == 2 {
                    offset
                } else {
                    (round + offset) % count
                };
                let p = &plans[i];
                assert_ne!(previous, Some(&p.plan_id));
                previous = Some(&p.plan_id);
                let plays = (0..4)
                    .map(|sample| execute(&mut host, p, sample != 0))
                    .collect();
                samples[i].push(NumericalBatchCost {
                    plan: p.plan_id.clone(),
                    preparation_ns,
                    plays,
                });
            }
        }
        let costs = samples
            .into_iter()
            .map(|mut blocks| {
                blocks.sort_by_key(NumericalBatchCost::total_ns);
                blocks.remove(blocks.len() / 2)
            })
            .collect::<Vec<_>>();
        let winner = comparison.select(&costs).unwrap();
        assert_eq!(
            costs
                .iter()
                .find(|c| c.plan == winner.plan_id)
                .unwrap()
                .total_ns(),
            costs
                .iter()
                .map(NumericalBatchCost::total_ns)
                .min()
                .unwrap()
        );
        println!(
            "PAIR_SELECTION={}",
            serde_json::json!({"case":name,"winner":winner.plan_id,"strategies":strategies(winner),"costs":costs.iter().map(|c|serde_json::json!({"plan":c.plan,"plays":c.plays,"total":c.total_ns()})).collect::<Vec<_>>()})
        );
        execute(&mut host, winner, previous == Some(&winner.plan_id));
    }
}
