//! Test-only brute-force oracle for two explicitly modeled pulse offers.
//! Neither candidate selection, prefix pruning nor production scoring is used
//! to calculate the expected frontier. Ordinary Plan sealing is checked as a
//! separate contract for each known-feasible complete assignment.
use super::*;

const MILLIS: [[i128; 2]; 3] = [[1, 2], [2, 100], [3, 3]];

#[derive(Clone, Copy, Debug)]
struct Row {
    choices: usize,
    millis: i128,
}

fn oracle(gears: usize, capacity: [usize; 2], constrained: bool) -> Vec<Row> {
    assert!((2..=3).contains(&gears));
    (0..1 << gears)
        .filter_map(|choices| {
            let mut used = [0; 2];
            let mut millis = 0;
            for (gear, costs) in MILLIS.iter().enumerate().take(gears) {
                let host = (choices >> gear) & 1;
                // The second checked Gear demands two queue items in the
                // constrained fixture. Host B advertises one item.
                if constrained && gear == 1 && host == 1 {
                    return None;
                }
                used[host] += 1; // Each declared pulse reserves one timer unit.
                millis += costs[host];
            }
            (used[0] <= capacity[0] && used[1] <= capacity[1] && used[0] <= 2 && used[1] <= 2)
                .then_some(Row { choices, millis })
        })
        .collect()
}

fn choices(
    plot: &conduit_plot::CheckedPlot,
    hosts: &[HostAdvertisement],
    mask: usize,
) -> PlacementChoices {
    PlacementChoices {
        by_gear: plot
            .gears
            .iter()
            .enumerate()
            .map(|(gear, checked)| {
                let host = &hosts[(mask >> gear) & 1];
                (
                    checked.gear_id.clone(),
                    PlacementChoice {
                        host_id: host.host_id.clone(),
                        capability_id: host.capabilities[0].capability_id.clone(),
                    },
                )
            })
            .collect(),
    }
}

fn millis(value: i128) -> ExactRational {
    ExactRational::ratio(value, 1000, &mut ExactNumericWork::new(100_000_000)).unwrap()
}

fn selected_mask(
    plot: &conduit_plot::CheckedPlot,
    hosts: &[HostAdvertisement],
    plan: &Plan,
) -> usize {
    assert!(verify_plan(plan));
    let placements: Vec<_> = plan.fragments.iter().flat_map(|f| &f.placements).collect();
    assert_eq!(placements.len(), plot.gears.len());
    let mut mask = 0;
    for (gear, checked) in plot.gears.iter().enumerate() {
        let placement = placements
            .iter()
            .find(|p| p.gear_id == checked.gear_id)
            .unwrap();
        let host = hosts
            .iter()
            .position(|h| h.host_id == placement.host_id)
            .unwrap();
        let offered = &hosts[host];
        let capability = &offered.capabilities[0];
        assert_eq!(placement.boot_id, offered.boot_id);
        assert_eq!(placement.offer_generation, offered.offer_generation);
        assert_eq!(placement.capability_id, capability.capability_id);
        assert_eq!(placement.artifact_id, capability.implementation.artifact_id);
        assert_eq!(placement.resources.len(), 1);
        assert_eq!(placement.resources[0].units, 1);
        let expected_pool = offered
            .resources
            .iter()
            .find(|p| {
                p.class_id == capability.resource_requirements[0].class_id
                    && p.pool_id.as_str() != "00/unowned/alternate"
            })
            .unwrap();
        assert_eq!(placement.resources[0].pool_id, expected_pool.pool_id);
        mask |= host << gear;
    }
    mask
}

fn compare(
    plot: &conduit_plot::CheckedPlot,
    input: CostPlanningInputs<'_, '_>,
    capacity: [usize; 2],
    constrained: bool,
) {
    let mut observations: Vec<_> = input
        .observations
        .iter()
        .map(|t| t.observation().clone())
        .collect();
    for item in &mut observations {
        let host = input
            .hosts
            .iter()
            .position(|h| h.host_id == item.host_id)
            .unwrap();
        if item.class_id == input.hosts[host].capabilities[0].resource_requirements[0].class_id {
            item.unreserved_units = if item.pool_id.as_str() == "00/unowned/alternate" {
                0
            } else {
                capacity[host] as u32
            };
        }
    }
    let timed: Vec<_> = observations
        .iter()
        .zip(input.observations)
        .map(|(observation, original)| {
            TimedResourceObservation::admit(observation, original.window().clone()).unwrap()
        })
        .collect();
    let input = CostPlanningInputs {
        observations: &timed,
        ..input
    };
    let rows = oracle(plot.gears.len(), capacity, constrained);
    // Verify ordinary Plan sealing, independently of global candidate traversal.
    // Observed capacity is an extra live bound; Plan sealing sees advertised capacity.
    for row in &rows {
        let plan = plan_with_options(
            plot,
            input.hosts,
            &choices(plot, input.hosts, row.choices),
            input.bases,
            input.options,
        )
        .unwrap();
        assert_eq!(selected_mask(plot, input.hosts, &plan), row.choices);
    }
    for limit in [1, 4, 64] {
        let result = plan_global_realizations_with_costs(
            plot,
            input,
            GlobalPlacementBudget {
                maximum_states: limit,
            },
            &mut ExactNumericWork::new(100_000_000),
        );
        match result {
            Ok(actual) => {
                let mask = selected_mask(plot, input.hosts, &actual.plan);
                let expected = rows
                    .iter()
                    .find(|row| row.choices == mask)
                    .expect("selected assignment must belong to independent feasible set");
                assert_eq!(actual.score.known_upper_seconds, millis(expected.millis));
                assert_eq!(actual.score.unknown_operations, 0);
                assert_eq!(actual.score.unknown_transfers, 0);
                assert!(actual.states <= limit);
                if limit == 64 {
                    assert_eq!(actual.disposition, GlobalPlacementDisposition::Exhaustive);
                }
                match actual.disposition {
                    GlobalPlacementDisposition::Exhaustive => assert_eq!(
                        expected.millis,
                        rows.iter().map(|row| row.millis).min().unwrap()
                    ),
                    GlobalPlacementDisposition::StateLimit => assert_eq!(actual.states, limit),
                    GlobalPlacementDisposition::NumericLimit => {
                        panic!("fixture numeric budget unexpectedly exhausted")
                    }
                }
            }
            Err(GlobalPlacementRefusal::NoFeasibleAssignment {
                disposition,
                states,
                ..
            }) => {
                assert!(states <= limit);
                if limit == 64 {
                    assert_eq!(disposition, GlobalPlacementDisposition::Exhaustive);
                }
                match disposition {
                    GlobalPlacementDisposition::Exhaustive => assert!(
                        rows.is_empty(),
                        "exhaustive traversal lost a feasible complete assignment"
                    ),
                    GlobalPlacementDisposition::StateLimit => assert_eq!(states, limit),
                    GlobalPlacementDisposition::NumericLimit => {
                        panic!("fixture numeric budget unexpectedly exhausted")
                    }
                }
            }
            Err(other) => panic!("unexpected refusal: {other:?}"),
        }
    }
}

#[test]
fn unpruned_tiny_frontier_agrees_across_capacities_and_search_limits() {
    for extra in [false, true] {
        for constrained in [false, true] {
            exercise_configured(
                constrained,
                64,
                GlobalPlacementObjective::AggregateFulfillmentTime,
                false,
                extra,
                |hosts| {
                    for host in hosts {
                        host.capabilities[0].limits.max_active_instances = 2;
                    }
                },
                |_, _, _, plot, input| {
                    for capacity in [[1, 1], [2, 1], [1, 2], [2, 2]] {
                        compare(plot, input, capacity, constrained);
                    }
                },
            );
        }
    }
    // Explicit mathematical greedy trap: A cheapest on Host A, B only A.
    let rows = oracle(2, [1, 1], true);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].choices, 1);
    assert_eq!(rows[0].millis, 4);
}

#[test]
fn ambiguous_same_class_pool_does_not_prune_the_exact_owned_pool() {
    exercise_configured(
        false,
        64,
        GlobalPlacementObjective::AggregateFulfillmentTime,
        false,
        true,
        |hosts| {
            for (index, host) in hosts.iter_mut().enumerate() {
                host.capabilities[0].limits.max_active_instances = 2;
                let capability = &host.capabilities[0];
                let pool = host
                    .resources
                    .iter()
                    .find(|pool| pool.class_id == capability.resource_requirements[0].class_id)
                    .unwrap()
                    .clone();
                let mut alternate = pool.clone();
                alternate.pool_id = "00/unowned/alternate".into();
                alternate.capacity_units = 1;
                host.resources.push(alternate);
                host.resources.sort_by(|a, b| a.pool_id.cmp(&b.pool_id));
                host.bases.push(BaseProviderAdvertisement {
                    base_id: format!("fixture/oracle/base/{index}").into(),
                    provider_instance_id: format!("fixture/oracle/provider/{index}").into(),
                    provider_generation: 1,
                    implementation_id: "fixture/oracle/base@1".into(),
                    mechanism_family: "fixture/timer".into(),
                    enforcement_class: BaseEnforcementClass::Cooperative,
                    lifecycle: BaseLifecycle::Ready,
                    capability_ids: vec![capability.capability_id.clone()],
                    resource_pool_ids: vec![pool.pool_id],
                });
            }
        },
        |_, _, _, plot, input| compare(plot, input, [2, 1], false),
    );
}

#[test]
fn stale_observation_is_refused_before_optimization() {
    exercise_configured(
        false,
        64,
        GlobalPlacementObjective::AggregateFulfillmentTime,
        false,
        false,
        |_| {},
        |_, _, _, plot, input| {
            let timed: Vec<_> = input
                .observations
                .iter()
                .map(|item| {
                    let context = input
                        .contexts
                        .iter()
                        .find(|ctx| ctx.host.host_id == item.observation().host_id)
                        .unwrap();
                    let expired = CostObservationWindow::admit(
                        item.window().observed().clone(),
                        context.now.clone(),
                    )
                    .unwrap();
                    TimedResourceObservation::admit(item.observation(), expired).unwrap()
                })
                .collect();
            let input = CostPlanningInputs {
                observations: &timed,
                ..input
            };
            assert!(matches!(
                plan_global_realizations_with_costs(
                    plot,
                    input,
                    GlobalPlacementBudget { maximum_states: 64 },
                    &mut ExactNumericWork::new(100_000_000)
                ),
                Err(GlobalPlacementRefusal::Candidate(
                    CostSelectionError::Evidence(CostEvidenceRefusal::Stale)
                ))
            ));
        },
    );
}

#[test]
fn cheap_assignment_cannot_grant_unowned_authority() {
    exercise_configured(
        false,
        64,
        GlobalPlacementObjective::AggregateFulfillmentTime,
        false,
        false,
        |hosts| {
            for host in hosts {
                let offer = &mut host.capabilities[0];
                offer.authority_requirements.push(AuthorityRequirement {
                    contract_id: "fixture/oracle/authority@1".into(),
                    host_call_contract_id: WAIT_HOST_CALL_CONTRACT.into(),
                    subject_kind: offer.kind_id.clone(),
                });
            }
        },
        |global, _, _, plot, input| {
            for row in oracle(2, [1, 1], false) {
                assert!(plan_with_options(
                    plot,
                    input.hosts,
                    &choices(plot, input.hosts, row.choices),
                    input.bases,
                    input.options
                )
                .is_err());
            }
            assert!(matches!(
                global,
                Err(GlobalPlacementRefusal::Candidate(_))
                    | Err(GlobalPlacementRefusal::NoFeasibleAssignment {
                        disposition: GlobalPlacementDisposition::Exhaustive,
                        ..
                    })
            ));
        },
    );
}
