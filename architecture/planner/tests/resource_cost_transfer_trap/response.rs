//! Controlled premises only. This exercises the production search over a
//! checked pulse→Face Plot, not a real clock or a Host timing certification.
use super::*;
#[path = "coverage.rs"]
mod coverage;
use std::time::{Duration, Instant};

fn us(ticks: u64) -> ResponseBound {
    ResponseBound::WorstCase(MonotonicDuration::new(ticks, TemporalScale::Microseconds))
}

fn cord(plan: &Plan) -> &ConnectionId {
    &plan
        .fragments
        .iter()
        .flat_map(|f| &f.connections)
        .next()
        .unwrap()
        .connection_id
}

fn failure(result: Result<ScopedResponsePlacement, ScopedResponseError>) -> ResponseRefusal {
    let ScopedResponseError::Placement {
        reason:
            GlobalPlacementRefusal::NoFeasibleAssignment {
                disposition: GlobalPlacementDisposition::Exhaustive,
                ..
            },
        checks:
            ResponseChecks {
                missing: 1,
                refused: 1,
                first_refusal: Some(first),
            },
    } = result.unwrap_err()
    else {
        panic!("expected one refused and one unreviewed Plan")
    };
    first.1
}

#[test]
fn only_current_complete_response_profiles_compete() {
    exercise(
        false,
        |plot, inputs, local, remote, windows, codecs, transfers| {
            let ops = inputs
                .operations
                .iter()
                .map(|o| CostPlanningOperation {
                    demand: o.demand,
                    forecasts: o.forecasts,
                    requirements: o.requirements,
                    tie_policy: o.tie_policy,
                    intent: PerformanceIntent::BoundedResponse,
                    unavailable: o.unavailable,
                })
                .collect::<Vec<_>>();
            let inputs = CostPlanningInputs {
                operations: &ops,
                ..inputs
            };
            let subjects = inputs
                .hosts
                .iter()
                .zip(windows)
                .map(|(host, validity)| ResponseHost {
                    host,
                    validity,
                    dispatch: us(500),
                })
                .collect::<Vec<_>>();
            let terms = ops
                .iter()
                .map(|op| ResponseOperation {
                    demand: op.demand,
                    queue: us(500),
                    compute: us(10_000),
                })
                .collect::<Vec<_>>();
            let local_sign = SignId::from("fixture/review/local");
            let remote_sign = SignId::from("fixture/review/remote");
            let delivery = [ResponseCord {
                connection: cord(local),
                line: None,
                delivery: us(1500),
            }];
            let transfer = [ResponseCord {
                connection: cord(remote),
                line: Some(&inputs.options.line_offers[0]),
                delivery: us(101_000),
            }];
            let local_proof = ResponseProfile {
                sign: &local_sign,
                plan: local,
                hosts: &subjects[..1],
                operations: &terms,
                cords: &delivery,
            };
            let remote_proof = ResponseProfile {
                sign: &remote_sign,
                plan: remote,
                hosts: &subjects,
                operations: &terms,
                cords: &transfer,
            };
            let run = |profiles: &[ResponseProfile<'_>], ns, maximum_states| {
                plan_global_scoped_response(
                    plot,
                    inputs,
                    GlobalPlacementBudget { maximum_states },
                    MonotonicDuration::new(ns, TemporalScale::Nanoseconds),
                    profiles,
                    None,
                    &mut ExactNumericWork::new(100_000_000),
                )
            };
            let cold = |ns, limit| {
                run(
                    &[
                        ResponseProfile { ..local_proof },
                        ResponseProfile { ..remote_proof },
                    ],
                    ns,
                    limit,
                )
            };
            // Hard timing: 2 x (500us queue + 10ms compute), 2.5ms per Host
            // including resolution, and exactly one 1.5ms local or 101ms remote Cord.
            // Forecast: greedy selects 3ms remote vs 11ms local, excluding transfer.
            let start = Instant::now();
            let both = cold(127_000_000, 64).unwrap();
            let first = start.elapsed();
            let linked = plan_global_scoped_response(
                plot,
                inputs,
                GlobalPlacementBudget { maximum_states: 64 },
                MonotonicDuration::new(127, TemporalScale::Milliseconds),
                &[
                    ResponseProfile { ..local_proof },
                    ResponseProfile { ..remote_proof },
                ],
                Some(transfers),
                &mut ExactNumericWork::new(100_000_000),
            )
            .unwrap();
            assert_eq!(linked.placement().plan, *local);
            assert!(linked.placement().includes_transfer);
            assert_eq!(
                linked.placement().score.critical_path_upper_seconds,
                Some(duration(12).upper().seconds())
            );
            assert_eq!(linked.bound().required, Duration::from_millis(25));
            assert_eq!(linked.checks().refused, 0);
            assert_eq!(&both.placement().plan, remote);
            assert!(verify_plan(&both.placement().plan));
            assert_eq!(both.basis(), &remote_sign);
            assert_eq!(
                both.bound(),
                ResponseBreakdown {
                    dispatch: Duration::from_millis(1),
                    clock: Duration::from_millis(4),
                    queue: Duration::from_millis(1),
                    compute: Duration::from_millis(20),
                    delivery: Duration::from_millis(101),
                    required: Duration::from_millis(127)
                }
            );
            assert_eq!(both.deadline(), both.bound().required);
            assert_eq!(
                both.placement().disposition,
                GlobalPlacementDisposition::Exhaustive
            );
            assert_eq!(
                both.placement().score.known_upper_seconds,
                duration(3).upper().seconds()
            );
            let start = Instant::now();
            let admissible = cold(126_999_999, 64).unwrap();
            let second = start.elapsed();
            assert_eq!(&admissible.placement().plan, local);
            assert!(verify_plan(&admissible.placement().plan));
            assert_eq!(
                admissible.placement().score.known_upper_seconds,
                duration(11).upper().seconds()
            );
            assert_eq!(admissible.bound().required, Duration::from_millis(25));
            assert_eq!(
                admissible.checks().first_refusal.as_deref(),
                Some(&(
                    remote.plan_id.clone(),
                    ResponseRefusal::DeadlineExceeded {
                        required: Duration::from_millis(127),
                        deadline: Duration::from_nanos(126_999_999)
                    }
                ))
            );
            assert_eq!(cold(25_000_000, 64).unwrap().placement().plan, *local);
            assert!(matches!(
                cold(24_999_999, 64),
                Err(ScopedResponseError::Placement {
                    checks: ResponseChecks {
                        missing: 0,
                        refused: 2,
                        ..
                    },
                    ..
                })
            ));
            assert!(matches!(
                cold(127_000_000, 1),
                Err(ScopedResponseError::Placement {
                    reason: GlobalPlacementRefusal::NoFeasibleAssignment {
                        disposition: GlobalPlacementDisposition::StateLimit,
                        ..
                    },
                    ..
                })
            ));
            let first_only = cold(127_000_000, 3).unwrap();
            assert_eq!(
                first_only.placement().disposition,
                GlobalPlacementDisposition::StateLimit
            );
            assert_eq!(first_only.placement().complete_assignments, 1);
            assert!(first_only.bound().required <= first_only.deadline());
            eprintln!("controlled cold search elapsed={first:?}/{second:?} greedy={} local={} exact={:?} short={:?} limited={:?} states={}/{}/{}",
        remote.plan_id.as_str(),local.plan_id.as_str(),both.bound(),admissible.bound(),first_only.placement().disposition,both.placement().states,admissible.placement().states,first_only.placement().states);
            assert!(matches!(
                run(&[], 127_000_000, 64),
                Err(ScopedResponseError::Placement {
                    checks: ResponseChecks {
                        missing: 2,
                        refused: 0,
                        ..
                    },
                    ..
                })
            ));
            assert!(matches!(
                run(
                    &[
                        ResponseProfile { ..local_proof },
                        ResponseProfile { ..local_proof }
                    ],
                    127_000_000,
                    64
                ),
                Err(ScopedResponseError::AmbiguousEvidence)
            ));
            let reject = |proof: ResponseProfile<'_>| failure(run(&[proof], 127_000_000, 64));
            use ResponseRefusal as R;
            for (queue, expected) in [
                (ResponseBound::Unknown, R::UnknownBound),
                (ResponseBound::EstimateOnly, R::EstimateOnly),
                (
                    ResponseBound::WorstCase(MonotonicDuration::new(
                        u64::MAX,
                        TemporalScale::Seconds,
                    )),
                    R::Overflow,
                ),
            ] {
                let mut bad = terms.clone();
                // Two maximum whole-second terms force checked overflow.
                // A lone maximum plus a subsecond remainder still fits.
                for operation in &mut bad {
                    operation.queue = queue;
                }
                assert_eq!(
                    reject(ResponseProfile {
                        operations: &bad,
                        ..local_proof
                    }),
                    expected
                );
            }
            let mut incomplete = terms.clone();
            incomplete[1].compute = us(0);
            assert_eq!(
                reject(ResponseProfile {
                    operations: &incomplete,
                    ..local_proof
                }),
                R::InvalidBound
            );
            let changed =
                conduit_signal::encode_signal(&conduit_signal::Signal::new(true, 0).unwrap());
            let payload = [CostInput {
                port: terms[1].demand.inputs()[0].port,
                value: &changed,
            }];
            let mut wrong = terms.clone();
            wrong[1].demand =
                CostDemand::admit_with_catalog(&plot.gears[1], &payload, &[], codecs).unwrap();
            assert_eq!(
                reject(ResponseProfile {
                    operations: &wrong,
                    ..local_proof
                }),
                R::DemandChanged
            );
            let mut changed = local.clone();
            changed.fragments[0].connections[0].item_capacity += 1;
            assert_eq!(
                reject(ResponseProfile {
                    plan: &changed,
                    ..local_proof
                }),
                R::PlanChanged
            );
            // Expiry is exclusive. The ordinary observation is current at
            // tick 102. It cannot support a 25ms response ending at 127.
            let resource_horizon = |expiry| {
                let observations = inputs
                    .observations
                    .iter()
                    .map(|o| {
                        let window = o.window();
                        TimedResourceObservation::admit(
                            o.observation(),
                            CostObservationWindow::admit(
                                window.observed().clone(),
                                MonotonicInstant::new(expiry, window.observed().clock().clone())
                                    .unwrap(),
                            )
                            .unwrap(),
                        )
                        .unwrap()
                    })
                    .collect::<Vec<_>>();
                plan_global_scoped_response(
                    plot,
                    CostPlanningInputs {
                        observations: &observations,
                        ..inputs
                    },
                    GlobalPlacementBudget { maximum_states: 64 },
                    MonotonicDuration::new(25, TemporalScale::Milliseconds),
                    &[ResponseProfile { ..local_proof }],
                    None,
                    &mut ExactNumericWork::new(100_000_000),
                )
            };
            assert_eq!(failure(resource_horizon(127)), R::Stale);
            assert_eq!(&resource_horizon(128).unwrap().placement().plan, local);

            let clock = windows[0].observed().clock();
            let recent = CostObservationWindow::admit(
                MonotonicInstant::new(101, clock.clone()).unwrap(),
                windows[0].expires().clone(),
            )
            .unwrap();
            assert_eq!(
                reject(ResponseProfile {
                    hosts: &[ResponseHost {
                        validity: &recent,
                        ..subjects[0]
                    }],
                    ..local_proof
                }),
                R::Stale
            );
            let changed_quality = MonotonicClockIdentity::new(
                clock.host_id().clone(),
                clock.boot_id().clone(),
                clock.basis_id().to_owned(),
                clock.scale(),
                clock.resolution_ticks(),
                clock.uncertainty_ticks() + 1,
            )
            .unwrap();
            let revised = CostObservationWindow::admit(
                MonotonicInstant::new(100, changed_quality.clone()).unwrap(),
                MonotonicInstant::new(1000, changed_quality).unwrap(),
            )
            .unwrap();
            assert_eq!(
                reject(ResponseProfile {
                    hosts: &[ResponseHost {
                        validity: &revised,
                        ..subjects[0]
                    }],
                    ..local_proof
                }),
                R::ClockChanged
            );
            let mut other = inputs.hosts[0].clone();
            other.boot_id = "other/boot".into();
            assert_eq!(
                reject(ResponseProfile {
                    hosts: &[ResponseHost {
                        host: &other,
                        ..subjects[0]
                    }],
                    ..local_proof
                }),
                R::HostChanged
            );
            let mut old = inputs.hosts[0].clone();
            old.offer_generation.0 += 1;
            assert_eq!(
                reject(ResponseProfile {
                    hosts: &[ResponseHost {
                        host: &old,
                        ..subjects[0]
                    }],
                    ..local_proof
                }),
                R::HostChanged
            );
            let expires =
                MonotonicInstant::new(106, windows[0].observed().clock().clone()).unwrap();
            let short =
                CostObservationWindow::admit(windows[0].observed().clone(), expires).unwrap();
            assert_eq!(
                reject(ResponseProfile {
                    hosts: &[ResponseHost {
                        validity: &short,
                        ..subjects[0]
                    }],
                    ..local_proof
                }),
                R::Stale
            );
            assert_eq!(
                reject(ResponseProfile {
                    hosts: &[ResponseHost {
                        validity: &windows[1],
                        ..subjects[0]
                    }],
                    ..local_proof
                }),
                R::ClockChanged
            );
            assert_eq!(
                reject(ResponseProfile {
                    cords: &[],
                    ..remote_proof
                }),
                R::MissingCoverage
            );
            // Withdraw the actual Line. A retained profile and fast producer
            // estimate cannot restore hard eligibility.
            let mut lost = inputs.options.line_offers[0].clone();
            lost.availability.availability = LineAvailability::Unavailable;
            let without = CostPlanningInputs {
                options: PlanningOptions {
                    line_offers: &[lost],
                    ..inputs.options
                },
                ..inputs
            };
            let fallback = plan_global_scoped_response(
                plot,
                without,
                GlobalPlacementBudget { maximum_states: 64 },
                MonotonicDuration::new(127, TemporalScale::Milliseconds),
                &[
                    ResponseProfile { ..local_proof },
                    ResponseProfile { ..remote_proof },
                ],
                None,
                &mut ExactNumericWork::new(100_000_000),
            )
            .unwrap();
            assert_eq!(fallback.placement().plan, *local);
            assert!(fallback.placement().refused_assignments > 0);
            let mut foreign = inputs.options.line_offers[0].clone();
            foreign.availability.sign_id = "other/line/sign".into();
            assert_eq!(
                reject(ResponseProfile {
                    cords: &[ResponseCord {
                        line: Some(&foreign),
                        ..transfer[0]
                    }],
                    ..remote_proof
                }),
                R::LineChanged
            );
            assert_eq!(
                reject(ResponseProfile {
                    cords: &[ResponseCord {
                        line: None,
                        ..transfer[0]
                    }],
                    ..remote_proof
                }),
                R::LineChanged
            );
            assert_eq!(
                reject(ResponseProfile {
                    cords: &[ResponseCord {
                        delivery: ResponseBound::Unknown,
                        ..transfer[0]
                    }],
                    ..remote_proof
                }),
                R::UnknownBound
            );
        },
    );
}
