//! Replay captured worker observations at their own producer instants.
use super::*;

// Scoped to one immutable Plan and the two fixed requests. Never persist
// measurements across a new Host, Boot, artifact or change of residency.
#[derive(Default)]
pub(super) struct Samples {
    adapter_us: [[u64; 2]; 2],
    conditions: Option<[CostExecutionCondition; 2]>,
}

impl Samples {
    pub(super) fn use_fixture_times(&mut self) {
        self.adapter_us = [[900_000, 300_000], [180_000, 50_000]];
    }
}

pub(super) fn compare(
    plan: &Plan,
    hosts: &[HostAdvertisement; 3],
    records: &[Snapshot; 2],
    mut workers: Option<&mut [StdHost; 2]>,
    pool: &mut HostedSharedPool<2, 256, 32>,
    round: usize,
    calibration: &mut Samples,
) {
    let members = &plan.fragments[0].shared_pools[0].realization_envelope;
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profile = conduit_plot::ProfileCatalog::new();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    let gear = conduit_plot::parse_with_startup(
        "plot answer {\n model: llm/generate(maximum-input-bytes = 4096, maximum-context-items = 1, maximum-output-bytes = 4096, maximum-work-units = 4096, maximum-history-items = 0)\n}\n",
        &startup,&profile).unwrap().gears.remove(0);
    let kind = gear.inputs[0].value_kind.clone();
    let codec_id = ArtifactId::from("proof/paired-utf8@1");
    let codecs = [CostInputCodec::admit(&kind, &codec_id, 4096, |bytes| {
        validate_primitive_info(TEXT_INFO_ID, bytes)
            .map_err(|_| CostEvidenceRefusal::InvalidWorkInput)
    })
    .unwrap()];
    let measured = round == 2;
    let physical_workers = workers.is_none();
    let metric_id = ArtifactId::from(if measured {
        "proof/exact-request@1"
    } else {
        "proof/input-bytes@1"
    });
    let metric = if measured {
        CostWorkMetric::admit(&metric_id, 1, 1, |_| Ok(1)).unwrap()
    } else {
        CostWorkMetric::admit(&metric_id, 1, 4096, |d| Ok(d.input_bytes() as u64)).unwrap()
    };
    let calibration_id = ArtifactId::from(METRIC);
    let revision = CostCalibrationRevision::new(&calibration_id, 1).unwrap();
    let revisions = [PoolCostCalibrationRevision::new(calibration_id.clone(), 1).unwrap()];
    let prior_signs = hosts[1..]
        .iter()
        .map(|h| sign(h, &format!("{round}/prior")))
        .collect::<Vec<_>>();
    let current_signs = hosts[1..]
        .iter()
        .map(|h| sign(h, &format!("{round}/current")))
        .collect::<Vec<_>>();
    let mut prior = Vec::new();
    let mut current = Vec::new();
    let mut indices = Vec::new();
    for (i, record) in records.iter().enumerate() {
        let host = &hosts[i + 1];
        let index = members
            .iter()
            .position(|r| r.host_id == host.host_id)
            .unwrap();
        let member = &members[index];
        assert!(record.hard.is_current_for(member));
        assert_eq!(record.hard.health, PoolRealizationHealth::Ready);
        let offer = host
            .capabilities
            .iter()
            .find(|o| o.capability_id == member.capability_id)
            .unwrap();
        let memory = host
            .resources
            .iter()
            .find(|r| r.pool_id.as_str() == "std/local-model-memory")
            .unwrap();
        prior.push(
            record
                .prior
                .bind(host, offer, memory, &prior_signs[i], revision, &record.now)
                .unwrap(),
        );
        current.push(
            record
                .current
                .bind(
                    host,
                    offer,
                    memory,
                    &current_signs[i],
                    revision,
                    &record.now,
                )
                .unwrap(),
        );
        println!(
            "realization={index} worker={} health={:?} residency={:?}",
            host.host_id.as_str(),
            record.hard.health,
            current[i].execution_observation().unwrap().condition()
        );
        indices.push(index as u16);
    }
    let historical = prior
        .iter()
        .map(|s| s.execution_observation().unwrap())
        .collect::<Vec<_>>();
    let live = current
        .iter()
        .map(|s| s.execution_observation().unwrap())
        .collect::<Vec<_>>();
    let conditions = [0, 1].map(|i| live[i].condition());
    assert_eq!(
        *calibration.conditions.get_or_insert(conditions),
        conditions,
        "calibration residency changed"
    );
    let samples = &calibration.adapter_us;
    let executions = live
        .iter()
        .map(|e| e.pool_evaluation(&revisions[0]).unwrap())
        .collect::<Vec<_>>();
    let evaluations = records
        .iter()
        .enumerate()
        .map(|(i, r)| PoolCostEvaluation {
            host: &hosts[i + 1],
            now: &r.now,
            calibrations: &revisions,
            executions: std::slice::from_ref(&executions[i]),
        })
        .collect::<Vec<_>>();
    let hard = records.each_ref().map(|r| r.hard.clone());
    let pool_id = &plan.fragments[0].shared_pools[0].pool_id;
    let mut occupied = Vec::new();
    let mut assignments = Vec::new();
    let mut observed = [0; 2];
    let mut order = [0, 1];
    // The two calibration rounds run one identical request on both Hosts.
    // Mixed dispatch is free to choose either Host first.
    for turn in 1u8..=4 {
        let request = if measured {
            usize::from(turn != 1)
        } else {
            round
        };
        let payload: &[u8] = if !measured && turn == 4 {
            &[b'x'; 512]
        } else {
            exchange::REQUESTS[request]
        };
        let size = payload.len();
        let value = ValuePayload {
            value_kind: kind.clone(),
            encoded: payload.to_vec(),
        };
        let token = turn + 4 * round as u8;
        let inputs = [CostInput {
            port: &gear.inputs[0].port_id,
            value: &value,
        }];
        let demand = CostDemand::admit_with_catalog(&gear, &inputs, &[], &codecs)
            .unwrap()
            .with_work_metric(&metric)
            .unwrap();
        let operation = PoolOperationId::from(format!("pair/operation/{token}").as_str());
        let models = historical
            .iter()
            .enumerate()
            .map(|(i, e)| {
                CostServiceModel::admit(
                    e.source(),
                    demand.class(),
                    &metric,
                    if measured {
                        micros(samples[request][i])
                    } else {
                        point(if i == 0 { 2 } else { 1 })
                    },
                    CostNonServiceStages {
                        setup: Some(point(if measured || i == 0 { 0 } else { 256 })),
                        queue: Some(point(0)),
                        transfer: Some(point(0)),
                    },
                )
                .unwrap()
            })
            .collect::<Vec<_>>();
        let predictions = models
            .iter()
            .map(|m| m.predict(demand, &mut numeric()).unwrap())
            .collect::<Vec<_>>();
        let forecasts = predictions
            .iter()
            .enumerate()
            .map(|(i, p)| {
                p.bind()
                    .unwrap()
                    .with_execution_assumption(&historical[i])
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let (costs, accounts): (Vec<_>, Vec<_>) = forecasts
            .iter()
            .enumerate()
            .map(|(i, forecast)| {
                let prepared = prepare_pool_cost_forecast(
                    PoolForecastPreparation {
                        plan,
                        fragment_index: 0,
                        pool: pool_id,
                        operation: &operation,
                        demand_identity: [token; 32],
                        realization: indices[i],
                        request: demand,
                        forecast,
                        current_host: &hosts[i + 1],
                        current_calibration: revision,
                        now: &records[i].now,
                        current_execution: Some(&live[i]),
                        tolerance: RationalQuantity::new(
                            ExactRational::ratio(1, 1_000_000_000, &mut numeric()).unwrap(),
                            Unit::resolve("s").unwrap(),
                            QuantityRole::Linear,
                        )
                        .unwrap(),
                    },
                    &mut numeric(),
                )
                .unwrap();
                (prepared.cost, prepared.account)
            })
            .unzip();
        let result = pool
            .admit_new_operation_with_costs(
                operation,
                MemberKey([token; 32]),
                &hard,
                format!("pair/select/{token}").into(),
                [token; 32],
                &costs,
                &evaluations,
            )
            .unwrap();
        result.account.validate(plan).unwrap();
        assert_eq!(result.account.sources.len(), 2);
        for source in &result.account.sources {
            assert_eq!(source.availability, PoolCostSourceAvailability::Known);
        }
        println!(
            "round={round} turn={turn} bytes={size} occupied={} decision={:?} selected={:?}",
            result.population_before_selection.occupied_members,
            result.account.choice,
            result.account.evidence.selected_realization
        );
        if turn != 3 {
            assert_eq!(
                result.account.choice,
                Some(PoolCostChoiceBasis::MinimumPredictedCompletion)
            );
            let binding =
                LocalModelPoolDemand::from_dispatch(plan, &result, &accounts, [token; 32], demand)
                    .unwrap();
            let SharedPoolAdmissionOutcome::Selected { member, .. } = result.admission else {
                panic!("expected selection")
            };
            let i = indices
                .iter()
                .position(|index| *index == member.placement.realization)
                .unwrap();
            if turn == 2 {
                assert_ne!(order[0], i);
            } else if measured {
                assert_eq!(
                    samples[request][i],
                    samples[request][0].min(samples[request][1])
                );
            } else {
                assert_eq!(i, usize::from(turn == 4));
            }
            if turn <= 2 {
                order[usize::from(turn - 1)] = i;
                assignments.push(sessions::Assignment {
                    selection: result.account.evidence,
                    demand: binding,
                });
            }
            occupied.push(member);
        } else {
            assert!(matches!(
                result.admission,
                SharedPoolAdmissionOutcome::Refused(_)
            ));
            assert_eq!(
                result.account.evidence.disposition,
                PoolSelectionDisposition::CapacityRefused
            );
            assert_eq!(pool.population(), 2);
            let mut remaining = occupied.len();
            // Line records use Host order. Admissions and releases use turn order.
            if order[0] == 1 {
                assignments.swap(0, 1);
            }
            let by_host = order
                .map(|turn_index| exchange::REQUESTS[if measured { turn_index } else { round }]);
            observed = sessions::handshake(
                plan,
                hosts,
                &assignments,
                workers.take(),
                by_host,
                |progress| match progress {
                    sessions::Progress::Ready => {
                        for member in &occupied {
                            pool.trigger(*member).unwrap();
                        }
                    }
                    sessions::Progress::Released(i) => {
                        pool.release(occupied[order[i]]).unwrap();
                        remaining -= 1;
                        assert_eq!(pool.population() as usize, remaining);
                    }
                },
            );
            assert_eq!(remaining, 0);
            occupied.clear();
        }
        if turn == 4 {
            for member in occupied.drain(..) {
                pool.fail_preparation(member).unwrap();
            }
            assert_eq!(pool.population(), 0);
        }
    }
    if measured && physical_workers {
        for (request, host) in order.into_iter().enumerate() {
            println!("request={request} host={} predicted_adapter_us={} observed_adapter_us={} absolute_error_us={}",hosts[host+1].host_id.as_str(),samples[request][host],observed[host],observed[host].abs_diff(samples[request][host]));
        }
    } else if !measured {
        calibration.adapter_us[round] = observed;
    }
}

fn micros(us: u64) -> CostDurationRange {
    assert!(us > 0);
    duration(i128::from(us), "us")
}
fn numeric() -> ExactNumericWork {
    ExactNumericWork::new(100_000_000)
}
fn point(ms: i128) -> CostDurationRange {
    duration(ms, "ms")
}
fn duration(amount: i128, unit: &str) -> CostDurationRange {
    let q = RationalQuantity::new(
        ExactRational::from_i128(amount),
        Unit::resolve(unit).unwrap(),
        QuantityRole::Linear,
    )
    .unwrap();
    let duration = CostDuration::admit(q, &mut numeric()).unwrap();
    CostDurationRange::admit(duration, duration, &mut numeric()).unwrap()
}
