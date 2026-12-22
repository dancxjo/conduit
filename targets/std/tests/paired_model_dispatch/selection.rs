//! Replay captured worker observations at their own producer instants.
use super::*;

pub(super) fn compare(
    plan: &Plan,
    hosts: &[HostAdvertisement; 3],
    records: &[Snapshot; 2],
    mut workers: Option<&mut [StdHost; 2]>,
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
    let metric_id = ArtifactId::from("proof/input-bytes@1");
    let metric =
        CostWorkMetric::admit(&metric_id, 1, 4096, |d| Ok(d.input_bytes() as u64)).unwrap();
    let calibration_id = ArtifactId::from(METRIC);
    let revision = CostCalibrationRevision::new(&calibration_id, 1).unwrap();
    let revisions = [PoolCostCalibrationRevision::new(calibration_id.clone(), 1).unwrap()];
    let prior_signs = hosts[1..]
        .iter()
        .map(|h| sign(h, "prior"))
        .collect::<Vec<_>>();
    let current_signs = hosts[1..]
        .iter()
        .map(|h| sign(h, "current"))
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
    let mut pool =
        HostedSharedPool::<2, 256, 32>::new(plan, 0, pool_id.clone(), NodeId(10), 1).unwrap();
    let mut occupied = Vec::new();
    let mut assignments = Vec::new();
    // Controlled service curves cross at 256 bytes. These are policy probes,
    // never estimates of either physical provider's measured performance.
    for (turn, size, expected) in [
        (1u8, exchange::REQUESTS[0].len(), Some(0)),
        (2, exchange::REQUESTS[1].len(), Some(1)),
        (3, 1, None),
        (4, 512, Some(1)),
    ] {
        let value = ValuePayload {
            value_kind: kind.clone(),
            encoded: if turn <= 2 {
                exchange::REQUESTS[usize::from(turn - 1)].to_vec()
            } else {
                vec![b'x'; size]
            },
        };
        let inputs = [CostInput {
            port: &gear.inputs[0].port_id,
            value: &value,
        }];
        let demand = CostDemand::admit_with_catalog(&gear, &inputs, &[], &codecs)
            .unwrap()
            .with_work_metric(&metric)
            .unwrap();
        let operation = PoolOperationId::from(format!("pair/operation/{turn}").as_str());
        let models = historical
            .iter()
            .enumerate()
            .map(|(i, e)| {
                CostServiceModel::admit(
                    e.source(),
                    demand.class(),
                    &metric,
                    point(if i == 0 { 2 } else { 1 }),
                    CostNonServiceStages {
                        setup: Some(point(if i == 0 { 0 } else { 256 })),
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
                        demand_identity: [turn; 32],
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
                MemberKey([turn; 32]),
                &hard,
                format!("pair/select/{turn}").into(),
                [turn; 32],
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
            "turn={turn} bytes={size} occupied={} decision={:?} selected={:?}",
            result.population_before_selection.occupied_members,
            result.account.choice,
            result.account.evidence.selected_realization
        );
        if let Some(i) = expected {
            assert_eq!(
                result.account.choice,
                Some(PoolCostChoiceBasis::MinimumPredictedCompletion)
            );
            let binding =
                LocalModelPoolDemand::from_dispatch(plan, &result, &accounts, [turn; 32], demand)
                    .unwrap();
            let SharedPoolAdmissionOutcome::Selected { member, .. } = result.admission else {
                panic!("expected selection")
            };
            assert_eq!(member.placement.realization, indices[i]);
            if turn <= 2 {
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
            sessions::handshake(
                plan,
                hosts,
                &assignments,
                workers.take(),
                |progress| match progress {
                    sessions::Progress::Ready => {
                        for member in &occupied {
                            pool.trigger(*member).unwrap();
                        }
                    }
                    sessions::Progress::Released(i) => {
                        pool.release(occupied[i]).unwrap();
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
}

fn numeric() -> ExactNumericWork {
    ExactNumericWork::new(100_000_000)
}
fn point(ms: i128) -> CostDurationRange {
    let q = RationalQuantity::new(
        ExactRational::from_i128(ms),
        Unit::resolve("ms").unwrap(),
        QuantityRole::Linear,
    )
    .unwrap();
    let duration = CostDuration::admit(q, &mut numeric()).unwrap();
    CostDurationRange::admit(duration, duration, &mut numeric()).unwrap()
}
