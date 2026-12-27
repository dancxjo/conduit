//! Replan and retain a matching profile for the changed transport. Matching
//! the supplied Plan and meeting the time budget alone must not suffice.
use super::*;

fn check(short: bool) {
    exercise(false, |plot, inputs, local, remote, windows, _, _| {
        let mut line = inputs.options.line_offers[0].clone();
        let template = if short {
            local
        } else {
            line.contract.reliability = LineReliability::BestEffort;
            remote
        };
        let options = PlanningOptions {
            connection_byte_capacity: inputs.options.connection_byte_capacity - u32::from(short),
            line_offers: std::slice::from_ref(&line),
            ..inputs.options
        };
        let choices = PlacementChoices {
            by_gear: template
                .fragments
                .iter()
                .flat_map(|f| &f.placements)
                .map(|g| {
                    (
                        g.gear_id.clone(),
                        PlacementChoice {
                            host_id: g.host_id.clone(),
                            capability_id: g.capability_id.clone(),
                        },
                    )
                })
                .collect(),
        };
        let plan = plan_with_options(plot, inputs.hosts, &choices, inputs.bases, options).unwrap();
        assert!(verify_plan(&plan));
        let operations = inputs
            .operations
            .iter()
            .map(|o| CostPlanningOperation {
                intent: PerformanceIntent::BoundedResponse,
                demand: o.demand,
                forecasts: o.forecasts,
                requirements: o.requirements,
                tie_policy: o.tie_policy,
                unavailable: o.unavailable,
            })
            .collect::<Vec<_>>();
        let hosts = inputs
            .hosts
            .iter()
            .zip(windows)
            .take(plan.fragments.len())
            .map(|(host, validity)| ResponseHost {
                host,
                validity,
                dispatch: us(500),
            })
            .collect::<Vec<_>>();
        let terms = operations
            .iter()
            .map(|o| ResponseOperation {
                demand: o.demand,
                queue: us(500),
                compute: us(10_000),
            })
            .collect::<Vec<_>>();
        let result = plan_global_scoped_response(
            plot,
            CostPlanningInputs {
                operations: &operations,
                options,
                ..inputs
            },
            GlobalPlacementBudget { maximum_states: 64 },
            MonotonicDuration::new(1, TemporalScale::Seconds),
            &[ResponseProfile {
                sign: &SignId::from("fixture/review/transport"),
                plan: &plan,
                hosts: &hosts,
                operations: &terms,
                cords: &[ResponseCord {
                    connection: cord(&plan),
                    line: (!short).then_some(&line),
                    delivery: us(101_000),
                }],
            }],
            None,
            &mut ExactNumericWork::new(100_000_000),
        );
        assert_eq!(failure(result), ResponseRefusal::UnsupportedRealization);
    });
}

#[test]
fn matching_profile_cannot_promise_delivery_on_a_best_effort_line() {
    check(false);
}

#[test]
fn one_byte_short_queue_cannot_carry_the_submitted_item() {
    check(true);
}
