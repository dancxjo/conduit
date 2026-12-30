//! Identical trace for all disciplines. Synthetic producer clock samples
//! exercise measurement uncertainty, not physical worker performance.
use super::*;

#[test]
fn mixed_dispatch_compares_turns_aging_and_resource_pressure() {
    let (hosts, plan, gear) = fixture();
    let members = &plan.fragments[0].shared_pools[0].realization_envelope;
    let pool_id = &plan.fragments[0].shared_pools[0].pool_id;
    let workers = &hosts[1..];
    let indices = [0, 1].map(|i| {
        members
            .iter()
            .position(|m| m.host_id == workers[i].host_id)
            .unwrap()
    });
    let kind = KindId::from(conduit_ai::GENERATION_REQUEST_VALUE_KIND);
    let codec = ArtifactId::from("fixture/pool-prompt-codec@1");
    let codecs = [CostInputCodec::admit(&kind, &codec, 4096, prompt_codec).unwrap()];
    let metric_id = ArtifactId::from("fixture/pool-input-bytes@1");
    let metric = CostWorkMetric::admit(&metric_id, 1, 4096, input_bytes).unwrap();
    let calibration = ArtifactId::from("fixture/mixed@1");
    let revision = CostCalibrationRevision::new(&calibration, 1).unwrap();
    let revisions = [PoolCostCalibrationRevision::new(calibration.clone(), 1).unwrap()];
    let signs = [SignId::from("mixed/compact"), SignId::from("mixed/wide")];
    let sources = bind_sources(workers, &signs, revision, 50, 100);
    let clocks = workers
        .iter()
        .map(|h| window(h, 60, 100).observed().clone())
        .collect::<Vec<_>>();
    let evaluations = workers
        .iter()
        .zip(&clocks)
        .map(|(host, now)| PoolCostEvaluation {
            host,
            now,
            calibrations: &revisions,
            executions: &[],
        })
        .collect::<Vec<_>>();
    let now = &clocks[0];
    // Compact 30 ms/byte, wide 10 ms/byte plus 100 ms setup.
    let service = [0, 1].map(|i| {
        let sample = window(&workers[i], 1, [31, 11][i]);
        CostMeasuredDuration::measure(sample.observed(), sample.expires(), &mut work())
            .unwrap()
            .range()
    });
    let attempt = |pool: &mut HostedSharedPool<2, 256, 32>,
                   current: &[PoolRealizationObservation],
                   step: usize| {
        let head = pool.next_waiting_forecast(now).unwrap().unwrap();
        let op = head.operation;
        let value = ValuePayload {
            value_kind: kind.clone(),
            encoded: vec![b'p'; op.admitted_bytes as usize],
        };
        let inputs = [CostInput {
            port: &gear.inputs[0].port_id,
            value: &value,
        }];
        let request = CostDemand::admit_with_catalog(&gear, &inputs, &[], &codecs)
            .unwrap()
            .with_work_metric(&metric)
            .unwrap();
        let predicted = [0, 1].map(|i| {
            let model = CostServiceModel::admit(
                &sources[i],
                request.class(),
                &metric,
                service[i],
                CostNonServiceStages {
                    setup: Some(point(i as i128, 10)),
                    queue: Some(point(0, 1)),
                    transfer: Some(point(0, 1)),
                },
            )
            .unwrap();
            model.predict(request, &mut work()).unwrap()
        });
        let forecasts = predicted.each_ref().map(|p| p.bind().unwrap());
        let costs = [0, 1].map(|i| {
            prepare_admitted_pool_cost_forecast(
                PoolForecastPreparation {
                    plan: head.plan,
                    fragment_index: 0,
                    pool: pool_id,
                    operation: &op.operation,
                    demand_identity: op.demand,
                    realization: indices[i] as u16,
                    request,
                    forecast: &forecasts[i],
                    current_host: &workers[i],
                    current_calibration: revision,
                    now: &clocks[i],
                    current_execution: None,
                    tolerance: time(1, 1_000_000_000),
                },
                &mut work(),
                head.owner,
            )
            .unwrap()
            .cost
        });
        let result = pool
            .admit_waiting_forecast(
                head.sequence,
                now,
                current,
                format!("mixed/step-{step}").as_str().into(),
                &costs,
                &evaluations,
            )
            .unwrap();
        result.outcome.account.validate(&plan).unwrap();
        result
    };
    replay(&plan, now, ready_workers(&plan, workers), indices, attempt);
}

fn replay(
    plan: &Plan,
    now: &MonotonicInstant,
    observations: Vec<PoolRealizationObservation>,
    indices: [usize; 2],
    attempt: impl Fn(
        &mut HostedSharedPool<2, 256, 32>,
        &[PoolRealizationObservation],
        usize,
    ) -> QueuedCostAdmission,
) {
    use PoolWaitingPolicy::*;
    let pool_id = &plan.fragments[0].shared_pools[0].pool_id;
    // IDs in arrival order: batch, A1, A2, B1, A3. Only the combined
    // policy starts with interactive work and gives B the second slot.
    for (policy, order) in [
        (
            InteractiveWithAging {
                maximum_bypasses: 3,
            },
            [1, 2, 3, 0, 4],
        ),
        (
            RequesterTurnWithAging {
                maximum_bypasses: 3,
            },
            [0, 1, 3, 2, 4],
        ),
        (
            InteractiveRequesterTurnWithAging {
                maximum_bypasses: 3,
            },
            [1, 3, 2, 0, 4],
        ),
    ] {
        let mut pool =
            HostedSharedPool::<2, 256, 32>::new(plan, 0, pool_id.clone(), NodeId(10), 1).unwrap();
        pool.enable_waiting_with_policy(
            PoolWaitingLimits {
                operations: 5,
                per_requester: 3,
                admitted_bytes: 24,
            },
            policy,
            now.clone(),
        )
        .unwrap();
        let requests = ["batch", "a", "a", "b", "a"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| QueuedPoolOperation {
                plan: plan.plan_id.clone(),
                pool: pool_id.clone(),
                operation: format!("mixed/op-{i}").as_str().into(),
                requester: name.into(),
                class: if i == 0 {
                    PoolWaitingClass::Batch
                } else {
                    PoolWaitingClass::Interactive
                },
                key: MemberKey([i as u8 + 1; 32]),
                demand: [i as u8 + 1; 32],
                admitted_bytes: if i == 0 { 20 } else { 1 },
                waiting_expires: MonotonicInstant::new(90, now.clock().clone()).unwrap(),
            })
            .collect::<Vec<_>>();
        for op in &requests {
            pool.queue_operation(op.clone(), now).unwrap();
        }
        let mut pressure = observations.clone();
        for worker in &mut pressure {
            for resource in &mut worker.resources {
                resource.unreserved_units = 0;
            }
        }
        let mut wide_only = pressure.clone();
        wide_only[indices[1]] = observations[indices[1]].clone();
        for (step, id) in order.into_iter().enumerate() {
            let admitted = attempt(
                &mut pool,
                if step == 1 { &wide_only } else { &observations },
                step,
            );
            assert_eq!(admitted.retired.as_ref(), Some(&requests[id]));
            assert!(admitted
                .decision
                .candidates
                .iter()
                .all(|c| c.bypasses as usize == step));
            if step == 3 {
                assert_eq!(admitted.decision.reason, PoolWaitingChoiceReason::Aged);
            }
            if step == 1 && matches!(policy, InteractiveRequesterTurnWithAging { .. }) {
                assert_eq!(
                    admitted.decision.reason,
                    PoolWaitingChoiceReason::InteractiveRequesterTurn
                );
            }
            let SharedPoolAdmissionOutcome::Selected { member, .. } = admitted.outcome.admission
            else {
                panic!("expected occupation")
            };
            let worker = usize::from(id == 0 || step == 1);
            assert_eq!(usize::from(member.placement.realization), indices[worker]);
            // Each one-byte sample includes 2 ms endpoint uncertainty.
            let account = &admitted.outcome.account;
            let bytes = u64::from(requests[id].admitted_bytes);
            for (i, upper_ms) in [32 * bytes, 100 + 12 * bytes].into_iter().enumerate() {
                let candidate = &account.candidates[indices[i]];
                if step == 1 && i == 0 {
                    assert_eq!(candidate.admission, PoolCostHardDisposition::NotCurrent);
                    assert_eq!(candidate.cost, PoolCostDisposition::NotCompared);
                } else {
                    assert_eq!(candidate.admission, PoolCostHardDisposition::Eligible);
                    let PoolCostDisposition::Known {
                        upper_nanoseconds, ..
                    } = candidate.cost
                    else {
                        panic!("expected measured forecast")
                    };
                    assert_eq!(upper_nanoseconds, upper_ms * 1_000_000);
                }
            }
            assert_eq!(pool.population(), 1);
            pool.trigger(member).unwrap();
            if step == 1 {
                // The preferred compact worker lacks resources and the wide
                // worker is pinned. A failed attempt cannot spend a turn.
                let denied = attempt(&mut pool, &wide_only, 5);
                let SharedPoolAdmissionOutcome::Refused(reason) = denied.outcome.admission else {
                    panic!("occupied worker admitted twice")
                };
                assert_eq!(
                    reason.disposition,
                    PoolSelectionDisposition::CapacityRefused
                );
                assert!(denied.retired.is_none());
                assert_eq!((pool.population(), pool.waiting_population()), (1, 3));
                assert_eq!(denied.decision.operation, requests[order[2]].operation);
                assert!(pool.trigger(member).is_err());
            }
            pool.release(member).unwrap();
        }
        assert_eq!((pool.population(), pool.waiting_population()), (0, 0));
        // Losing both resource grants exhausts the envelope. Return custody
        // explicitly, with no implicit replay when resources come back.
        let mut last = requests[4].clone();
        last.key = MemberKey([6; 32]);
        last.operation = "mixed/exhausted".into();
        pool.queue_operation(last.clone(), now).unwrap();
        let denied = attempt(&mut pool, &pressure, 6);
        let SharedPoolAdmissionOutcome::Refused(reason) = denied.outcome.admission else {
            panic!("resource exhaustion admitted work")
        };
        assert_eq!(
            reason.disposition,
            PoolSelectionDisposition::EnvelopeExhausted
        );
        assert_eq!(denied.retired, Some(last));
        assert_eq!((pool.population(), pool.waiting_population()), (0, 0));
        assert_eq!(pool.plan_id(), &plan.plan_id);
    }
}
