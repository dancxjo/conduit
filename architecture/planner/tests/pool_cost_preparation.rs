//! Deterministic catalogue/provider fixtures through the ordinary pool runtime.
//! This proves demand and projection custody, not live Ollama performance.
mod common;
#[path = "pool_cost_preparation/mixed.rs"]
mod mixed;
#[allow(dead_code)] // The existing pool suite also uses the session-plan helpers.
#[path = "common/local_model_pool.rs"]
mod pool_fixture;
#[path = "pool_cost_preparation/prepared_dispatch.rs"]
mod prepared_dispatch;
use conduit_core::*;
use conduit_kernel::{shared_pool::MemberKey, NodeId};
use conduit_plan_lowering::shared_pool_runtime::*;
use conduit_planner::resource_cost::*;

fn work() -> ExactNumericWork {
    ExactNumericWork::new(1_000_000_000)
}
fn time(n: i128, d: i128) -> RationalQuantity {
    RationalQuantity::new(
        ExactRational::ratio(n, d, &mut work()).unwrap(),
        Unit::resolve("s").unwrap(),
        QuantityRole::Linear,
    )
    .unwrap()
}
fn point(n: i128, d: i128) -> CostDurationRange {
    let duration = CostDuration::admit(time(n, d), &mut work()).unwrap();
    CostDurationRange::admit(duration, duration, &mut work()).unwrap()
}
fn window(host: &HostAdvertisement, observed: u64, expires: u64) -> CostObservationWindow {
    let clock = MonotonicClockIdentity::new(
        host.host_id.clone(),
        host.boot_id.clone(),
        "pool/producer-clock".into(),
        TemporalScale::Milliseconds,
        1,
        0,
    )
    .unwrap();
    CostObservationWindow::admit(
        MonotonicInstant::new(observed, clock.clone()).unwrap(),
        MonotonicInstant::new(expires, clock).unwrap(),
    )
    .unwrap()
}
fn prompt_codec(bytes: &[u8]) -> Result<(), CostEvidenceRefusal> {
    validate_primitive_info(TEXT_INFO_ID, bytes).map_err(|_| CostEvidenceRefusal::InvalidWorkInput)
}
fn input_bytes(demand: CostDemand<'_>) -> Result<u64, CostEvidenceRefusal> {
    u64::try_from(demand.input_bytes()).map_err(|_| CostEvidenceRefusal::WorkLimit)
}

fn bind_sources<'a>(
    hosts: &'a [HostAdvertisement],
    signs: &'a [SignId],
    revision: CostCalibrationRevision<'a>,
    observed: u64,
    expires: u64,
) -> Vec<CostEvidenceSource<'a>> {
    hosts
        .iter()
        .zip(signs)
        .map(|(host, sign)| {
            CostEvidenceSource::bind(
                host,
                &host.capabilities[0],
                None,
                sign,
                revision,
                window(host, observed, expires),
            )
            .unwrap()
        })
        .collect()
}

#[test]
fn workload_forecast_and_independent_current_state_reach_atomic_pool_selection() {
    exercise_demand(1, 0, 0);
}

#[test]
fn larger_batch_demand_selects_the_other_worker_in_the_same_plan_envelope() {
    exercise_demand(20, 0, 1);
}

#[test]
fn queue_alone_crosses_the_completion_boundary_only_with_fresh_execution_evidence() {
    // Compact service takes 1/3 s. Wide takes 1 s setup + 1/10 s service.
    // Straddle the 23/30 s queue crossover outside the 1 ns projection tolerance.
    let below = exercise_demand(1, 766_666_665, 0);
    let above = exercise_demand(1, 766_666_668, 1);
    assert_eq!(below, above);
}

fn fixture() -> (Vec<HostAdvertisement>, Plan, conduit_plot::CheckedGear) {
    let providers = common::local_model::dual_local_model_providers();
    let expanded = pool_fixture::expanded();
    let hosts = vec![
        pool_fixture::consumer_host(&expanded.gears[0].checked_front()),
        providers[0].advertisement.clone(),
        providers[1].advertisement.clone(),
    ];
    let plan = pool_fixture::build_plan_with_policy(
        &hosts,
        SharedPoolSelectionPolicy::MinimumPredictedCompletionThenCapacity,
    );
    assert!(plan.activations.is_empty());
    assert!(verify_plan(&plan));
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profile = conduit_plot::ProfileCatalog::new();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    let gear = conduit_plot::parse_with_startup(
        "plot answer {\n model: llm/generate(maximum-input-bytes = 4096, maximum-context-items = 1, maximum-output-bytes = 1024, maximum-work-units = 4096, maximum-history-items = 0)\n}\n",
        &startup, &profile).unwrap().gears.remove(0);
    (hosts, plan, gear)
}

fn ready_workers(plan: &Plan, hosts: &[HostAdvertisement]) -> Vec<PoolRealizationObservation> {
    plan.fragments[0].shared_pools[0]
        .realization_envelope
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let host = hosts.iter().find(|h| h.host_id == r.host_id).unwrap();
            PoolRealizationObservation {
                host_id: r.host_id.clone(),
                boot_id: r.boot_id.clone(),
                offer_generation: r.offer_generation,
                capability_id: r.capability_id.clone(),
                implementation_id: r.implementation_id.clone(),
                artifact_id: r.artifact_id.clone(),
                health: PoolRealizationHealth::Ready,
                sign_id: format!("current/member-{i}").into(),
                resources: common::resource_observations(std::slice::from_ref(host)),
            }
        })
        .collect::<Vec<_>>()
}

fn exercise_demand(demand_bytes: usize, queue_ns: u64, expected_provider: usize) -> PlanId {
    let (hosts, plan, gear) = fixture();
    let original_plan_id = plan.plan_id.clone();
    let pool_id = plan.fragments[0].shared_pools[0].pool_id.clone();
    let members = &plan.fragments[0].shared_pools[0].realization_envelope;
    let kind = KindId::from(conduit_ai::GENERATION_REQUEST_VALUE_KIND);
    let codec_revision = ArtifactId::from("fixture/pool-prompt-codec@1");
    let codecs = [CostInputCodec::admit(&kind, &codec_revision, 4096, prompt_codec).unwrap()];
    let value = ValuePayload {
        value_kind: kind.clone(),
        encoded: vec![b'p'; demand_bytes],
    };
    let inputs = [CostInput {
        port: &gear.inputs[0].port_id,
        value: &value,
    }];
    let metric_id = ArtifactId::from("fixture/pool-input-bytes@1");
    let metric = CostWorkMetric::admit(&metric_id, 1, 4096, input_bytes).unwrap();
    let request = CostDemand::admit_with_catalog(&gear, &inputs, &[], &codecs)
        .unwrap()
        .with_work_metric(&metric)
        .unwrap();
    let calibration_id = ArtifactId::from("fixture/pool-calibration@1");
    let revision = CostCalibrationRevision::new(&calibration_id, 1).unwrap();
    let signs = [
        SignId::from("forecast/compact"),
        SignId::from("forecast/wide"),
    ];
    let historical_signs = [
        SignId::from("execution/historical-compact"),
        SignId::from("execution/historical-wide"),
    ];
    let current_signs = [
        SignId::from("execution/current-compact"),
        SignId::from("execution/current-wide"),
    ];
    let sources = bind_sources(&hosts[1..], &signs, revision, 10, 30);
    let historical_sources = bind_sources(&hosts[1..], &historical_signs, revision, 1, 2);
    let current_sources = bind_sources(&hosts[1..], &current_signs, revision, 12, 19);
    let condition = CostExecutionCondition::Warm {
        residency_revision: 7,
    };
    let historical = historical_sources
        .iter()
        .map(|s| CostExecutionObservation::admit(s, condition).unwrap())
        .collect::<Vec<_>>();
    let current = current_sources
        .iter()
        .map(|s| CostExecutionObservation::admit(s, condition).unwrap())
        .collect::<Vec<_>>();
    let models = [
        CostServiceModel::admit(
            &sources[0],
            request.class(),
            &metric,
            point(1, 3),
            CostNonServiceStages {
                setup: Some(point(0, 1)),
                queue: Some(point(i128::from(queue_ns), 1_000_000_000)),
                transfer: Some(point(0, 1)),
            },
        )
        .unwrap(),
        CostServiceModel::admit(
            &sources[1],
            request.class(),
            &metric,
            point(1, 10),
            CostNonServiceStages {
                setup: Some(point(1, 1)),
                queue: Some(point(0, 1)),
                transfer: Some(point(0, 1)),
            },
        )
        .unwrap(),
    ];
    let predicted = models
        .iter()
        .map(|m| m.predict(request, &mut work()).unwrap())
        .collect::<Vec<_>>();
    let forecasts = predicted
        .iter()
        .zip(&historical)
        .map(|(f, h)| f.bind().unwrap().with_execution_assumption(h).unwrap())
        .collect::<Vec<_>>();
    let now = hosts[1..]
        .iter()
        .map(|h| MonotonicInstant::new(15, window(h, 10, 30).observed().clock().clone()).unwrap())
        .collect::<Vec<_>>();
    let operation = PoolOperationId::from("operation/exact-work");
    let prepare = |index: usize,
                   request,
                   budget: &mut ExactNumericWork,
                   head: Option<&WaitingForecastHead>| {
        let input = PoolForecastPreparation {
            plan: head.map_or(&plan, |h| h.plan),
            fragment_index: 0,
            pool: &pool_id,
            operation: head.map_or(&operation, |h| &h.operation.operation),
            demand_identity: [9; 32],
            realization: members
                .iter()
                .position(|r| r.host_id == hosts[index + 1].host_id)
                .unwrap() as u16,
            request,
            forecast: &forecasts[index],
            current_host: &hosts[index + 1],
            current_calibration: revision,
            now: &now[index],
            current_execution: Some(&current[index]),
            tolerance: time(1, 1_000_000_000),
        };
        match head {
            Some(h) => prepare_admitted_pool_cost_forecast(input, budget, h.owner),
            None => prepare_pool_cost_forecast(input, budget),
        }
    };
    let prepare_reference =
        |i, request, budget: &mut ExactNumericWork| prepare(i, request, budget, None);
    // An unconditional forecast must not attribute an unused execution sample.
    let unconditional = predicted[0].bind().unwrap();
    let independent = prepare_pool_cost_forecast(
        PoolForecastPreparation {
            plan: &plan,
            fragment_index: 0,
            pool: &pool_id,
            operation: &operation,
            demand_identity: [9; 32],
            realization: members
                .iter()
                .position(|r| r.host_id == hosts[1].host_id)
                .unwrap() as u16,
            request,
            forecast: &unconditional,
            current_host: &hosts[1],
            current_calibration: revision,
            now: &now[0],
            current_execution: Some(&current[1]),
            tolerance: time(1, 1_000_000_000),
        },
        &mut work(),
    )
    .unwrap();
    assert!(independent.account.current_execution.is_none());
    let prepared = (0..2)
        .map(|i| prepare_reference(i, request, &mut work()).ok().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        prepared[0].cost.duration().upper_nanoseconds(),
        queue_ns + (demand_bytes as u64 * 1_000_000_000).div_ceil(3)
    );
    assert_eq!(
        prepared[0].account.work.as_ref().unwrap().3,
        demand_bytes as u64
    );
    assert_eq!(prepared[0].account.input_bytes, demand_bytes);
    for item in &prepared {
        assert_eq!(
            item.account.configuration_digest,
            conduit_core::pool_operation_configuration_digest(
                &request.class().gear().configuration
            )
        );
        assert_eq!(item.account.inputs.len(), request.inputs().len());
        for (retained, original) in item.account.inputs.iter().zip(request.inputs()) {
            assert_eq!(retained.port, *original.port);
            assert_eq!(retained.kind, original.value.value_kind);
            assert_eq!(retained.bytes, original.value.encoded.len());
            assert_eq!(
                retained.digest,
                conduit_core::semantic_digest(
                    "conduit.std/local-model-completed-input@1",
                    &original.value.encoded
                )
            );
        }
    }
    // A retained forecast must identify the actual operation it prepared, so
    // inspection cannot join another request's stages by Host or total alone.
    for item in &prepared {
        assert_eq!(item.account.binding.plan, plan.plan_id);
        assert_eq!(item.account.binding.pool, pool_id);
        assert_eq!(item.account.binding.operation, operation);
        assert_eq!(item.account.binding.demand, [9; 32]);
        assert_eq!(item.account.binding.realization, item.cost.realization());
    }
    assert_eq!(
        prepared[0]
            .account
            .stages
            .service
            .unwrap()
            .upper()
            .seconds(),
        ExactRational::ratio(demand_bytes as i128, 3, &mut work()).unwrap()
    );
    assert_eq!(prepared[0].cost.observed().ticks(), 10);
    assert_eq!(prepared[0].cost.expires().ticks(), 30);
    assert_eq!(
        prepared[0]
            .account
            .execution_assumption
            .as_ref()
            .unwrap()
            .0
            .window
            .expires()
            .ticks(),
        2
    );
    assert!(prepared[0]
        .cost
        .supporting_signs()
        .contains(&historical_signs[0]));
    let changed_value = ValuePayload {
        value_kind: kind.clone(),
        encoded: vec![b'p', b'p'],
    };
    let changed_inputs = [CostInput {
        port: &gear.inputs[0].port_id,
        value: &changed_value,
    }];
    let changed_request = CostDemand::admit_with_catalog(&gear, &changed_inputs, &[], &codecs)
        .unwrap()
        .with_work_metric(&metric)
        .unwrap();
    let mut budget = work();
    assert!(matches!(
        prepare_reference(0, changed_request, &mut budget),
        Err(PoolForecastPreparationRefusal::Forecast(
            CostEvidenceRefusal::WorkExtentChanged
        ))
    ));
    assert_eq!(budget.spent(), 0);
    assert!(matches!(
        prepare_reference(0, request, &mut ExactNumericWork::new(0)),
        Err(PoolForecastPreparationRefusal::Preparation(
            PoolCostPreparationRefusal::Duration(_)
        ))
    ));
    let (forecasts, costs): (Vec<_>, Vec<_>) =
        prepared.into_iter().map(|p| (p.account, p.cost)).unzip();
    let calibration = [PoolCostCalibrationRevision::new(calibration_id.clone(), 1).unwrap()];
    let changed = PoolCostCalibrationRevision::new(calibration_id.clone(), 2).unwrap();
    assert!(matches!(
        current[0].pool_evaluation(&changed),
        Err(CostEvidenceRefusal::Scope(CostScopeChange::Calibration))
    ));
    let execution = current
        .iter()
        .map(|e| e.pool_evaluation(&calibration[0]).unwrap())
        .collect::<Vec<_>>();
    let evaluations = hosts[1..]
        .iter()
        .zip(&now)
        .map(|(host, now)| PoolCostEvaluation {
            host,
            now,
            calibrations: &calibration,
            executions: &execution,
        })
        .collect::<Vec<_>>();
    let observations = ready_workers(&plan, &hosts);
    let mut pool =
        HostedSharedPool::<2, 256, 32>::new(&plan, 0, pool_id.clone(), NodeId(10), 1).unwrap();
    let selected = pool
        .admit_new_operation_with_costs(
            operation.clone(),
            MemberKey([1; 32]),
            &observations,
            "selection/exact-work".into(),
            [9; 32],
            &costs,
            &evaluations,
        )
        .unwrap();
    selected.account.validate(&plan).unwrap();
    let dispatch = prepared_dispatch::Dispatch {
        plan: &plan,
        queued: QueuedPoolOperation {
            plan: plan.plan_id.clone(),
            pool: plan.fragments[0].shared_pools[0].pool_id.clone(),
            operation: operation.clone(),
            requester: "requester/checked".into(),
            class: PoolWaitingClass::Batch,
            key: MemberKey([1; 32]),
            demand: [9; 32],
            admitted_bytes: demand_bytes.try_into().unwrap(),
            waiting_expires: MonotonicInstant::new(25, now[0].clock().clone()).unwrap(),
        },
        now: &now[0],
        observations: &observations,
        evaluations: &evaluations,
        baseline: &selected.account,
    };
    if queue_ns > 0 && expected_provider == 1 {
        dispatch.check_expiry(&costs, &hosts);
    }
    dispatch.exercise(|head, i| {
        prepare(i, request, &mut work(), Some(head))
            .ok()
            .unwrap()
            .cost
    });
    assert_eq!(
        selected.account.choice,
        Some(PoolCostChoiceBasis::MinimumPredictedCompletion)
    );
    assert_eq!(selected.account.candidates.len(), 2);
    assert!(selected
        .account
        .candidates
        .iter()
        .all(|c| c.admission == PoolCostHardDisposition::Eligible
            && matches!(c.cost, PoolCostDisposition::Known { .. })));
    for forecast in forecasts {
        let receipt = selected
            .account
            .sources
            .iter()
            .find(|s| s.realization == forecast.binding.realization)
            .unwrap();
        assert!(forecast.matches_pool_source(receipt));
        let mut altered = receipt.clone();
        altered.supporting_signs.clear();
        assert!(!forecast.matches_pool_source(&altered));
        altered = receipt.clone();
        altered.expected_execution = None;
        assert!(!forecast.matches_pool_source(&altered));
        altered = receipt.clone();
        altered.observed = receipt.current_execution.as_ref().unwrap().observed.clone();
        assert!(!forecast.matches_pool_source(&altered));
    }
    let selected_index = members
        .iter()
        .position(|r| r.host_id == hosts[expected_provider + 1].host_id)
        .unwrap() as u16;
    let SharedPoolAdmissionOutcome::Selected { member, evidence } = selected.admission else {
        panic!("expected an admitted worker")
    };
    assert_eq!(member.placement.realization, selected_index);
    assert!(evidence
        .observation_sign_ids
        .contains(&historical_signs[expected_provider]));
    assert!(evidence
        .observation_sign_ids
        .contains(&current_signs[expected_provider]));
    assert_eq!(pool.population(), 1);
    pool.trigger(member).unwrap();
    pool.release(member).unwrap();
    assert_eq!(pool.population(), 0);
    assert_eq!(plan.plan_id, original_plan_id);
    assert!(verify_plan(&plan));
    original_plan_id
}
