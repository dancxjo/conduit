use super::*;

#[test]
fn actual_native_completion_joins_atomic_dispatch_and_rejects_wrong_input() {
    for terminal in [
        LocalModelAdapterTerminal::Produced,
        LocalModelAdapterTerminal::Truncated,
        LocalModelAdapterTerminal::Refused,
        LocalModelAdapterTerminal::Failed,
        LocalModelAdapterTerminal::Cancelled,
        LocalModelAdapterTerminal::ProviderLost,
        LocalModelAdapterTerminal::InvalidStructuredResult,
    ] {
        inspect_terminal(terminal);
    }
}
fn inspect_terminal(terminal: LocalModelAdapterTerminal) {
    let input = b"custody";
    inspect_dispatch(
        native_fixture_for_terminal(terminal),
        input,
        terminal,
        |host, mut member| {
            let mut output = Vec::with_capacity(4096);
            assert_eq!(
                host.execute_local_model_pool_member(&mut member, input, &mut output),
                terminal
            );
            let owned = member.prepare_completed_work().unwrap().into_owned();
            host.release_local_model_pool_member(member).unwrap();
            assert!(owned.as_borrowed().first_chunk_latency().is_none());
            owned
        },
    );
}

/// Run an actual worker against a controlled cost forecast and atomic selection.
/// Keep the dispatch and compare its receipt after the worker releases its resources.
pub(super) fn inspect_dispatch(
    fixture: NativeFixture,
    input: &[u8],
    terminal: LocalModelAdapterTerminal,
    run: impl FnOnce(
        &mut StdHost,
        crate::AdmittedLocalModelPoolMember,
    ) -> crate::OwnedLocalModelCompletedWork,
) {
    use conduit_kernel::{shared_pool::MemberKey, NodeId};
    use conduit_observatory::CostExplanationRefusal;
    use conduit_plan_lowering::shared_pool_runtime::*;
    let NativeFixture {
        mut host,
        gear,
        mut plan,
        consumer,
        ..
    } = fixture;
    for fragment in &mut plan.fragments {
        fragment.shared_pools[0].selection_policy =
            SharedPoolSelectionPolicy::MinimumPredictedCompletionThenCapacity;
    }
    plan = seal_plan(
        PlotIdentity {
            source_document_id: plan.source_document_id.clone(),
            checked_plot_id: plan.checked_plot_id.clone(),
            expanded_plot_id: plan.expanded_plot_id.clone(),
        },
        plan.fragments,
    );
    let advertisement = host.advertisement().clone();
    let pool_id = plan.fragments[0].shared_pools[0].pool_id.clone();
    let envelope = &plan.fragments[0].shared_pools[0].realization_envelope[0];
    let calibration_id = ArtifactId::from("fixture/inspection-calibration@1");
    let revision = CostCalibrationRevision::new(&calibration_id, 1).unwrap();
    let observe = |host: &StdHost, stage: &str| {
        let signs = (0..envelope.resources.len())
            .map(|i| SignId::from(format!("fixture/{stage}/resource/{i}")))
            .collect::<Vec<_>>();
        host.observe_local_model_pool_realization(
            envelope,
            format!("fixture/{stage}/provider").into(),
            &signs,
        )
        .unwrap()
    };
    let metric_id = ArtifactId::from("fixture/input-bytes@1");
    let metric =
        CostWorkMetric::admit(&metric_id, 1, 4096, |d| Ok(d.input_bytes() as u64)).unwrap();
    let numeric = || ExactNumericWork::new(100_000_000);
    let time = |n| {
        RationalQuantity::new(
            ExactRational::from_i128(n),
            Unit::resolve("ms").unwrap(),
            QuantityRole::Linear,
        )
        .unwrap()
    };
    let point = |n| {
        let duration = CostDuration::admit(time(n), &mut numeric()).unwrap();
        CostDurationRange::admit(duration, duration, &mut numeric()).unwrap()
    };
    with_demand(&gear, input, |demand| {
        let unmeasured = demand;
        let demand = demand.with_work_metric(&metric).unwrap();
        use crate::hosted_local_model::{ModelCostSampler, ModelCostSamplingPolicy};
        use crate::TimerAdapter;
        let mut timer = crate::ThreadTimer;
        let mut sampler = ModelCostSampler::admit(
            &advertisement,
            &envelope.capability_id,
            ModelCostSamplingPolicy {
                validity_microseconds: 1_000_000,
                maximum_sampling_microseconds: 500_000,
                minimum_interval_microseconds: 1_000,
                maximum_attempts: 2,
            },
        )
        .unwrap();
        let prior_sign = SignId::from("fixture/inspection-forecast");
        let prior = host
            .observe_local_model_execution(&mut sampler, &prior_sign, revision, &mut timer)
            .unwrap();
        let historical = prior.execution_observation().unwrap();
        let model = CostServiceModel::admit(
            prior.source(),
            demand.class(),
            &metric,
            point(1),
            CostNonServiceStages {
                setup: Some(point(0)),
                queue: Some(point(0)),
                transfer: Some(point(0)),
            },
        )
        .unwrap();
        let prediction = model.predict(demand, &mut numeric()).unwrap();
        let forecast = prediction
            .bind()
            .unwrap()
            .with_execution_assumption(&historical)
            .unwrap();
        // Test pacing only. Never sleep or retry inside the sampler or Play.
        std::thread::sleep(std::time::Duration::from_millis(1));
        let observation = observe(&host, "current");
        let current_sign = SignId::from("fixture/inspection-current");
        let sample = host
            .observe_local_model_execution(&mut sampler, &current_sign, revision, &mut timer)
            .unwrap();
        let frame = serde_json::to_vec(&sample.report().unwrap()).unwrap();
        let received: crate::hosted_local_model::ModelExecutionReport =
            serde_json::from_slice(&frame).unwrap();
        let worker: conduit_core::HostAdvertisement =
            serde_json::from_slice(&serde_json::to_vec(&advertisement).unwrap()).unwrap();
        let offer = worker
            .capabilities
            .iter()
            .find(|o| o.capability_id == envelope.capability_id)
            .unwrap();
        let memory = worker
            .resources
            .iter()
            .find(|r| r.pool_id.as_str() == "std/local-model-memory")
            .unwrap();
        let now = timer
            .monotonic_observation(&advertisement.host_id, &advertisement.boot_id)
            .unwrap();
        let bound = received
            .bind(&worker, offer, memory, &current_sign, revision, &now)
            .unwrap();
        let current = bound.execution_observation().unwrap();
        println!("report_bytes={}", frame.len());
        println!(
            "execution_condition={:?} sample_us={} resident_bytes={:?} vram_bytes={:?}",
            current.condition(),
            sample.sampling_duration().ticks(),
            sample.state().resident_bytes,
            sample.state().vram_bytes
        );
        let operation = PoolOperationId::from("fixture/inspection-request");
        let prepared = prepare_pool_cost_forecast(
            PoolForecastPreparation {
                plan: &plan,
                fragment_index: 0,
                pool: &pool_id,
                operation: &operation,
                demand_identity: [7; 32],
                realization: 0,
                request: demand,
                forecast: &forecast,
                current_host: &advertisement,
                current_calibration: revision,
                now: &now,
                current_execution: Some(&current),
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
        let revisions = [PoolCostCalibrationRevision::new(calibration_id.clone(), 1).unwrap()];
        let evaluations = [PoolCostEvaluation {
            host: &advertisement,
            now: &now,
            calibrations: &revisions,
            executions: &[current.pool_evaluation(&revisions[0]).unwrap()],
        }];
        let mut pool =
            HostedSharedPool::<1, 256, 32>::new(&plan, 0, pool_id.clone(), NodeId(10), 1).unwrap();
        let dispatch = pool
            .admit_new_operation_with_costs(
                operation.clone(),
                MemberKey([7; 32]),
                std::slice::from_ref(&observation),
                "fixture/inspection-selection".into(),
                [7; 32],
                &[prepared.cost],
                &evaluations,
            )
            .unwrap();
        with_demand(&gear, b"changed", |changed| {
            assert!(LocalModelPoolDemand::from_forecast(
                &plan,
                &dispatch.account,
                &prepared.account,
                changed,
            )
            .is_err());
        });
        let bind = |account: &PoolForecastPreparationAccount, request| {
            LocalModelPoolDemand::from_forecast(&plan, &dispatch.account, account, request)
        };
        let mut account = prepared.account;
        assert!(bind(&account, unmeasured).is_err());
        account.input_count += 1;
        assert!(bind(&account, demand).is_err());
        account.input_count -= 1;
        account.input_bytes += 1;
        assert!(bind(&account, demand).is_err());
        account.input_bytes -= 1;
        account.work.as_mut().unwrap().3 += 1;
        assert!(bind(&account, demand).is_err());
        account.work.as_mut().unwrap().3 -= 1;
        account.work.as_mut().unwrap().1 += 1;
        assert!(bind(&account, demand).is_err());
        account.work.as_mut().unwrap().1 -= 1;
        let original_kind = account.source.kind_id.clone();
        account.source.kind_id = "fixture/different-kind".into();
        assert!(bind(&account, demand).is_err());
        account.source.kind_id = original_kind;
        let original_source = account.source.clone();
        account.source.boot_id = "fixture/wrong-boot".into();
        let wrong_boot = bind(&account, demand);
        account.source = original_source.clone();
        account.source.calibration_revision += 1;
        let wrong_revision = bind(&account, demand);
        account.source = original_source;
        let forecasts = std::slice::from_ref(&account);
        assert!(
            LocalModelPoolDemand::from_dispatch(&plan, &dispatch, forecasts, [8; 32], demand)
                .is_err()
        );
        assert!(
            LocalModelPoolDemand::from_dispatch(&plan, &dispatch, &[], [7; 32], demand).is_err()
        );
        let binding =
            LocalModelPoolDemand::from_dispatch(&plan, &dispatch, forecasts, [7; 32], demand)
                .unwrap();
        let mut fallback_pool =
            HostedSharedPool::<1, 256, 32>::new(&plan, 0, pool_id.clone(), NodeId(10), 1).unwrap();
        let fallback = fallback_pool
            .admit_new_operation_with_costs(
                operation,
                MemberKey([7; 32]),
                std::slice::from_ref(&observation),
                "fixture/inspection-selection".into(),
                [7; 32],
                &[],
                &evaluations,
            )
            .unwrap();
        assert_eq!(
            fallback.account.choice,
            Some(PoolCostChoiceBasis::CapacityReference)
        );
        let fallback_binding =
            LocalModelPoolDemand::from_dispatch(&plan, &fallback, &[], [7; 32], demand).unwrap();
        assert_eq!(
            serde_json::to_vec(&binding).unwrap(),
            serde_json::to_vec(&fallback_binding).unwrap()
        );
        let unbound = host.prepare_local_model_pool_member(
            &plan,
            dispatch.account.evidence.clone(),
            &consumer,
        );
        assert_eq!(
            (
                wrong_boot.is_err(),
                wrong_revision.is_err(),
                unbound.is_err()
            ),
            (true, true, true),
            "foreign Boot, changed calibration, and unbound selection must each refuse"
        );
        let member = host
            .prepare_local_model_pool_member_for_bound_request(
                &plan,
                dispatch.account.evidence.clone(),
                &consumer,
                &binding,
            )
            .unwrap();
        let held = observe(&host, "held");
        assert!(!held.resources.is_empty());
        for ((before, during), binding) in observation
            .resources
            .iter()
            .zip(&held.resources)
            .zip(&envelope.resources)
        {
            assert_eq!(
                during.unreserved_units + binding.units,
                before.unreserved_units
            );
            assert_eq!(before.utilized_units + binding.units, during.utilized_units);
        }
        let owned = run(&mut host, member);
        let released = observe(&host, "released");
        for (before, after) in observation.resources.iter().zip(&released.resources) {
            assert_eq!(before.unreserved_units, after.unreserved_units);
            assert_eq!(before.utilized_units, after.utilized_units);
        }
        let completed = owned.as_borrowed();
        let mut accounts = [account];
        let report = completed
            .render_dispatch_inspection(&plan, &dispatch, &accounts, &mut numeric())
            .unwrap();
        assert!(report.contains(&format!("native_completion_outcome={terminal:?}")));
        assert!(report.contains("measured_scope=adapter-call"));
        assert!(report.contains("queue_latency=not-measured"));
        let first = completed.first_chunk_latency().map_or_else(
            || "absent".to_owned(),
            |latency| latency.ticks().to_string(),
        );
        assert!(
            report.contains(&format!("first_admitted_chunk_ticks={first} "))
                || report.contains(&format!("first_admitted_chunk_ticks={first}\n"))
        );
        assert!(!report.contains(std::str::from_utf8(input).unwrap()));
        println!("\n{report}");
        let population = pool.population();
        for _ in 0..8 {
            assert_eq!(
                completed
                    .render_dispatch_inspection(&plan, &dispatch, &accounts, &mut numeric())
                    .unwrap(),
                report
            );
        }
        assert_eq!(pool.population(), population);
        let original_configuration = accounts[0].configuration_digest;
        let mut changed_configuration = completed.realization().configuration.clone();
        let bound = changed_configuration
            .iter_mut()
            .find(|entry| entry.key == "maximum-output-bytes")
            .unwrap();
        bound.value = ConfigurationValue::U64(512);
        accounts[0].configuration_digest =
            pool_operation_configuration_digest(&changed_configuration);
        assert_eq!(
            completed.render_dispatch_inspection(&plan, &dispatch, &accounts, &mut numeric()),
            Err(CostExplanationRefusal::InconsistentSelection)
        );
        accounts[0].configuration_digest = original_configuration;
        accounts[0].inputs[0].digest = pool_operation_input_digest(b"changed");
        assert_eq!(
            completed.render_dispatch_inspection(&plan, &dispatch, &accounts, &mut numeric()),
            Err(CostExplanationRefusal::InconsistentSelection)
        );
    });
}
