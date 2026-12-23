use super::*;

#[test]
fn only_exact_feasible_plans_compete_even_when_estimates_prefer_another() {
    exercise_configured(
        false,
        64,
        GlobalPlacementObjective::AggregateFulfillmentTime,
        false,
        false,
        |_| {},
        |global, greedy, _, plot, inputs| {
            let fast = global.unwrap().plan;
            let slow = greedy.unwrap().plan;
            assert_ne!(fast.plan_id, slow.plan_id);
            let operations = inputs
                .operations
                .iter()
                .map(|op| CostPlanningOperation {
                    demand: op.demand,
                    forecasts: op.forecasts,
                    requirements: op.requirements,
                    tie_policy: op.tie_policy,
                    intent: PerformanceIntent::BoundedResponse,
                    unavailable: op.unavailable,
                })
                .collect::<Vec<_>>();
            let bounded = CostPlanningInputs {
                operations: &operations,
                ..inputs
            };
            let run = |facts: &[TimingFacts], maximum_states| {
                plan_global_bounded_response(
                    plot,
                    bounded,
                    GlobalPlacementBudget { maximum_states },
                    GlobalDeadline {
                        deadline_us: 110_000,
                        maximum_resource_units: 2,
                        whole_plan_facts: facts,
                    },
                    &mut ExactNumericWork::new(100_000_000),
                )
            };
            let fact = |plan: &Plan, wcet_us| TimingFacts {
                realization_id: plan.plan_id.as_str().to_owned(),
                finite_capacity: 2,
                resource_units: 2,
                maximum_operations: None,
                wcet_us,
                basis_id: Some("fixture/whole-plan".into()),
            };
            let missed = fact(&fast, Some(110_001));
            let exact = fact(&slow, Some(110_000));
            let result = run(&[missed.clone(), exact.clone()], 64).unwrap();
            assert_eq!(result.placement.plan.plan_id, slow.plan_id);
            assert!(verify_plan(&result.placement.plan));
            assert_eq!(result.admission.total_wcet_us, 110_000);
            assert_eq!(result.admission.region_id, slow.plan_id.as_str());
            assert!(
                matches!(result.checks.first_refusal.as_deref(), Some((id, WcetRefusal::DeadlineExceeded { .. })) if id == &fast.plan_id)
            );
            let limited = run(&[fact(&fast, Some(5_000)), exact.clone()], 4).unwrap();
            assert_eq!(
                limited.placement.disposition,
                GlobalPlacementDisposition::StateLimit
            );
            assert_eq!(
                limited.admission.region_id,
                limited.placement.plan.plan_id.as_str()
            );
            let unknown = run(&[], 64).unwrap_err();
            assert!(matches!(
                unknown,
                GlobalDeadlineRefusal::Placement {
                    checks: DeadlineChecks {
                        missing_plans: 2,
                        refused_plans: 0,
                        first_refusal: None
                    },
                    ..
                }
            ));
            let both = run(&[fact(&fast, Some(5_000)), exact.clone()], 64).unwrap();
            assert_eq!(both.placement.plan.plan_id, fast.plan_id);
            assert!(matches!(
                run(&[exact.clone(), exact], 64),
                Err(GlobalDeadlineRefusal::DuplicatePlan)
            ));
            assert!(matches!(
                run(&[], 1),
                Err(GlobalDeadlineRefusal::Placement {
                    reason: GlobalPlacementRefusal::NoFeasibleAssignment {
                        disposition: GlobalPlacementDisposition::StateLimit,
                        ..
                    },
                    ..
                })
            ));
            for evidence in [
                missed,
                fact(&fast, None),
                TimingFacts {
                    resource_units: 3,
                    ..fact(&fast, Some(1))
                },
                TimingFacts {
                    basis_id: None,
                    ..fact(&fast, Some(1))
                },
            ] {
                let Err(GlobalDeadlineRefusal::Placement {
                    checks,
                    reason:
                        GlobalPlacementRefusal::NoFeasibleAssignment {
                            disposition: GlobalPlacementDisposition::Exhaustive,
                            ..
                        },
                }) = run(&[evidence], 64)
                else {
                    panic!("accepted unavailable or excessive bound")
                };
                assert!(checks.missing_plans > 0);
                assert_eq!(checks.refused_plans, 1);
            }
        },
    )
}
