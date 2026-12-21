use alloc::{format, vec};
use conduit_core::{
    kind_id, mandatory_sign_storage_requirement, seal_plan, ArtifactId, AuthorityGrantId, BootId,
    CancellationPolicy, CapabilityId, CapabilityLimits, CheckedFront, CheckedPlotId,
    ExecutionProfileId, ExpandedPlotId, ExpectedSign, ExpectedTerminal, FragmentId, GearId, HostId,
    ImplementationId, KindIdentity, OfferGeneration, PlacementId, PlanFragment, PlanId,
    PlannedSharedPool, PlanningRequestAuthority, PlayUnsatisfiedReason, PlotIdentity,
    PoolDeclarationId, PoolMemberLimits, PoolOperationId, PoolRealizationEnvelope,
    PoolRealizationHealth, PoolRealizationObservation, PoolSelectionDisposition, SharedPoolId,
    SignId, SignStorageBudget, SourceDocumentId, TerminalPolicy,
};
use conduit_kernel::{shared_pool::MemberKey, NodeId};

use super::*;

fn realization(index: u8) -> PoolRealizationEnvelope {
    PoolRealizationEnvelope {
        host_id: HostId::from(format!("worker-{index}")),
        boot_id: BootId::from(format!("worker-{index}/boot-1")),
        offer_generation: OfferGeneration(1),
        capability_id: CapabilityId::from(format!("worker-{index}/generate")),
        implementation_id: ImplementationId::from(format!("worker-{index}/ollama@1")),
        artifact_id: ArtifactId::from(format!("worker-{index}/model@sha256")),
        member_capacity: 1,
        resources: vec![],
        admitted_lines: vec![],
    }
}

fn pool() -> PlannedSharedPool {
    PlannedSharedPool {
        pool_id: SharedPoolId::from("model/workers"),
        declaration_id: PoolDeclarationId::from("model/pool/workers"),
        member_front: CheckedFront::new(vec![], vec![], vec![], None),
        maximum_members: 2,
        member_limits: PoolMemberLimits {
            queue_item_capacity: 1,
            queue_byte_capacity: 4_096,
            sign_item_capacity: 16,
            sign_byte_capacity: 2_048,
        },
        member_sessions_required: false,
        realization_envelope: vec![realization(0), realization(1)],
        selection_policy:
            conduit_core::SharedPoolSelectionPolicy::MoreUnreservedThenLessUtilizedThenPlanOrder,
        admission_authority: AuthorityGrantId::from("grant/model-workers"),
        consumers: vec![PlacementId::from("model-consumer")],
    }
}

fn fragment(pool: PlannedSharedPool) -> PlanFragment {
    let expected_sign = vec![
        ExpectedSign::PlanFragmentReceived,
        ExpectedSign::PlanTerminal,
    ];
    PlanFragment {
        plan_id: PlanId::from(""),
        fragment_id: FragmentId::from(""),
        source_document_id: SourceDocumentId::from("source/model-pool"),
        checked_plot_id: CheckedPlotId::from("checked/model-pool"),
        expanded_plot_id: ExpandedPlotId::from("expanded/model-pool"),
        completion_policy: conduit_core::PlanCompletionPolicy::Live,
        realization_backs: vec![],
        host_id: HostId::from("coordinator"),
        boot_id: BootId::from("coordinator/boot-1"),
        offer_generation: OfferGeneration(1),
        placements: vec![conduit_core::planned_gear_from_parts! {
            semantic_contract: Default::default(),
            placement_id: PlacementId::from("model-consumer"),
            gear_id: GearId::from("model-consumer"),
            kind_id: kind_id("test/model-consumer"),
            kind_contract_revision: KindIdentity::from("test/model-consumer@1"),
            execution_profile_id: ExecutionProfileId::from("test/hosted@1"),
            configuration: vec![],
            host_id: HostId::from("coordinator"),
            boot_id: BootId::from("coordinator/boot-1"),
            offer_generation: OfferGeneration(1),
            capability_id: CapabilityId::from("coordinator/model-consumer"),
            implementation_id: ImplementationId::from("coordinator/model-consumer@1"),
            artifact_id: ArtifactId::from("coordinator/image@1"),
            base: None,
            realization_characteristics: vec![],
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 1,
                max_queue_bytes: 4_096,
            },
            inputs: vec![],
            outputs: vec![],
            terminal_transductions: Vec::new(),
            host_calls: vec![],
            resources: vec![],
            authority: vec![],
            pool_references: vec![pool.pool_id.clone()],
        }],
        execution_regions: vec![],
        execution_fusions: vec![],
        states: vec![],
        connections: vec![],
        fore_ports: vec![],
        shared_pools: vec![pool],
        startup_dependencies: vec![],
        startup_order: vec![],
        cancellation_policy: CancellationPolicy::CancelAllAndRejectLateCompletion,
        terminal_policy: TerminalPolicy::RequireAllPlacementsAndConnections,
        expected_terminals: vec![ExpectedTerminal::PlanCompleted],
        expected_sign: expected_sign.clone(),
        sign_storage_budget: mandatory_sign_storage_requirement(&expected_sign).unwrap_or(
            SignStorageBudget {
                item_capacity: 0,
                byte_capacity: 0,
            },
        ),
        plan_fragments: vec![],
    }
}

fn plan() -> conduit_core::Plan {
    seal_plan(
        PlotIdentity {
            source_document_id: SourceDocumentId::from("source/model-pool"),
            checked_plot_id: CheckedPlotId::from("checked/model-pool"),
            expanded_plot_id: ExpandedPlotId::from("expanded/model-pool"),
        },
        vec![fragment(pool())],
    )
}

fn observation(
    index: u8,
    health: PoolRealizationHealth,
    sequence: u8,
) -> PoolRealizationObservation {
    let realization = realization(index);
    PoolRealizationObservation {
        host_id: realization.host_id,
        boot_id: realization.boot_id,
        offer_generation: realization.offer_generation,
        capability_id: realization.capability_id,
        implementation_id: realization.implementation_id,
        artifact_id: realization.artifact_id,
        health,
        sign_id: SignId::from(format!("sign/worker-{index}/{sequence}")),
        resources: vec![],
    }
}

fn key(value: u8) -> MemberKey {
    MemberKey([value; 32])
}

#[test]
fn invalid_selection_identity_does_not_consume_a_pool_slot() {
    let plan = plan();
    let mut pool = HostedSharedPool::<2, 32, 8>::new(
        &plan,
        0,
        SharedPoolId::from("model/workers"),
        NodeId(10),
        1,
    )
    .unwrap();
    let mut ready = [observation(0, PoolRealizationHealth::Ready, 1)];
    let request = PoolOperationId::from("request/1");
    let selected = SignId::from("sign/select/1");
    let observation_sign = ready[0].sign_id.clone();

    assert!(matches!(
        pool.admit_new_operation("".into(), key(1), &ready, selected.clone()),
        Err(SharedPoolRuntimeError::InvalidEvidence)
    ));
    assert!(matches!(
        pool.admit_new_operation(request.clone(), key(1), &ready, "".into()),
        Err(SharedPoolRuntimeError::InvalidEvidence)
    ));
    ready[0].sign_id = "".into();
    assert!(matches!(
        pool.admit_new_operation(request.clone(), key(1), &ready, selected.clone()),
        Err(SharedPoolRuntimeError::Observation(
            PoolObservationLoweringError::InvalidCurrentObservation
        ))
    ));
    assert_eq!(pool.population(), 0);

    ready[0].sign_id = observation_sign;
    let SharedPoolAdmissionOutcome::Selected { member, .. } = pool
        .admit_new_operation(request, key(1), &ready, selected)
        .unwrap()
    else {
        panic!("a valid operation should still admit after malformed evidence");
    };
    assert_eq!(pool.population(), 1);
    pool.fail_preparation(member).unwrap();
    assert_eq!(pool.population(), 0);
}

#[test]
fn hosted_controller_preserves_capacity_loss_and_replan_boundaries() {
    let plan = plan();
    let mut pool = HostedSharedPool::<2, 32, 8>::new(
        &plan,
        0,
        SharedPoolId::from("model/workers"),
        NodeId(10),
        1,
    )
    .unwrap();
    let ready = [
        observation(0, PoolRealizationHealth::Ready, 1),
        observation(1, PoolRealizationHealth::Ready, 1),
    ];
    let SharedPoolAdmissionOutcome::Selected {
        member: first,
        evidence: first_evidence,
    } = pool
        .admit_new_operation(
            PoolOperationId::from("request/1"),
            key(1),
            &ready,
            SignId::from("sign/select/1"),
        )
        .unwrap()
    else {
        panic!("first operation was refused")
    };
    assert_eq!(first.placement.realization, 0);
    assert_eq!(
        first_evidence.disposition,
        PoolSelectionDisposition::Selected
    );
    pool.trigger(first).unwrap();

    let SharedPoolAdmissionOutcome::Selected { member: second, .. } = pool
        .admit_new_operation(
            PoolOperationId::from("request/2"),
            key(2),
            &ready,
            SignId::from("sign/select/2"),
        )
        .unwrap()
    else {
        panic!("second operation was refused")
    };
    assert_eq!(second.placement.realization, 1);
    pool.trigger(second).unwrap();

    let SharedPoolAdmissionOutcome::Refused(capacity) = pool
        .admit_new_operation(
            PoolOperationId::from("request/3"),
            key(3),
            &ready,
            SignId::from("sign/select/3"),
        )
        .unwrap()
    else {
        panic!("full pool admitted a third operation")
    };
    assert_eq!(
        capacity.disposition,
        PoolSelectionDisposition::CapacityRefused
    );
    assert!(capacity
        .exhaustion_replan_events(
            &plan,
            HostId::from("coordinator"),
            BootId::from("coordinator/boot-1"),
            PlanningRequestAuthority::HostLocal,
            SignId::from("sign/must-not-replan")
        )
        .is_err());

    let lost = [
        observation(0, PoolRealizationHealth::Unavailable, 2),
        observation(1, PoolRealizationHealth::Ready, 2),
    ];
    let loss = pool
        .provider_lost(
            PoolOperationId::from("request/1"),
            first,
            &lost,
            SignId::from("sign/provider-lost/1"),
        )
        .unwrap();
    assert_eq!(loss.disposition, PoolSelectionDisposition::ProviderLost);
    assert!(loss
        .exhaustion_replan_events(
            &plan,
            HostId::from("coordinator"),
            BootId::from("coordinator/boot-1"),
            PlanningRequestAuthority::HostLocal,
            SignId::from("sign/must-not-replay")
        )
        .is_err());

    pool.release(second).unwrap();
    let SharedPoolAdmissionOutcome::Selected { member: later, .. } = pool
        .admit_new_operation(
            PoolOperationId::from("request/4"),
            key(4),
            &lost,
            SignId::from("sign/select/4"),
        )
        .unwrap()
    else {
        panic!("sealed fallback was refused")
    };
    assert_eq!(later.placement.realization, 1);

    let unavailable = [
        observation(0, PoolRealizationHealth::Unavailable, 3),
        observation(1, PoolRealizationHealth::Unavailable, 3),
    ];
    let SharedPoolAdmissionOutcome::Refused(exhausted) = pool
        .admit_new_operation(
            PoolOperationId::from("request/5"),
            key(5),
            &unavailable,
            SignId::from("sign/exhausted/5"),
        )
        .unwrap()
    else {
        panic!("unavailable envelope admitted work")
    };
    assert_eq!(
        exhausted.disposition,
        PoolSelectionDisposition::EnvelopeExhausted
    );
    let events = exhausted
        .exhaustion_replan_events(
            &plan,
            HostId::from("coordinator"),
            BootId::from("coordinator/boot-1"),
            PlanningRequestAuthority::HostLocal,
            SignId::from("sign/replan/5"),
        )
        .unwrap();
    assert!(matches!(
        events[0],
        conduit_core::ControlLoopEvent::PlayBecameUnsatisfied {
            reason: PlayUnsatisfiedReason::NoAdmittedPoolRealizationReady,
            ..
        }
    ));
}

#[path = "cost_tests.rs"]
mod cost_tests;

#[path = "cost_dependency_tests.rs"]
mod cost_dependency_tests;

#[path = "waiting_tests.rs"]
mod waiting_tests;

#[path = "waiting_policy_tests.rs"]
mod waiting_policy_tests;

#[path = "fair_progress_tests.rs"]
mod fair_progress_tests;

#[test]
fn stale_resource_cannot_shadow_a_busy_pool_or_occupy_a_member() {
    use conduit_core::{ResourceBinding, ResourceHealth, ResourceObservation};
    let mut planned = pool();
    planned.realization_envelope[0]
        .resources
        .push(ResourceBinding {
            pool_id: "worker/inference".into(),
            class_id: "inference".into(),
            units: 1,
            protected: None,
            compute: None,
            content: None,
        });
    let original = plan();
    let plan = seal_plan(
        PlotIdentity {
            source_document_id: original.source_document_id,
            checked_plot_id: original.checked_plot_id,
            expanded_plot_id: original.expanded_plot_id,
        },
        vec![fragment(planned)],
    );
    let mut pool = HostedSharedPool::<2, 32, 8>::new(
        &plan,
        0,
        SharedPoolId::from("model/workers"),
        NodeId(10),
        1,
    )
    .unwrap();
    let mut ready = observation(0, PoolRealizationHealth::Ready, 1);
    let busy = ResourceObservation {
        host_id: ready.host_id.clone(),
        boot_id: ready.boot_id.clone(),
        offer_generation: ready.offer_generation,
        pool_id: "worker/inference".into(),
        class_id: "inference".into(),
        health: ResourceHealth::Ready,
        unreserved_units: 0,
        utilized_units: 1,
        sign_id: "sign/busy".into(),
    };
    let stale = ResourceObservation {
        boot_id: "worker-0/old".into(),
        unreserved_units: 1,
        utilized_units: 0,
        sign_id: "sign/stale".into(),
        ..busy.clone()
    };
    for readings in [
        vec![stale.clone(), busy.clone()],
        vec![busy.clone(), stale],
        vec![busy.clone(), busy.clone()],
        vec![ResourceObservation {
            sign_id: "".into(),
            ..busy.clone()
        }],
    ] {
        ready.resources = readings;
        let result = pool.admit_new_operation(
            "request/rejected".into(),
            key(1),
            core::slice::from_ref(&ready),
            "sign/select".into(),
        );
        assert_eq!(pool.population(), 0);
        assert!(matches!(
            result,
            Err(SharedPoolRuntimeError::Observation(
                PoolObservationLoweringError::InvalidCurrentObservation
            ))
        ));
    }
    ready.resources = vec![busy.clone()];
    let alternate = observation(1, PoolRealizationHealth::Ready, 2);
    let SharedPoolAdmissionOutcome::Selected { member, .. } = pool
        .admit_new_operation(
            "request/alternate".into(),
            key(3),
            &[ready.clone(), alternate],
            "sign/alternate".into(),
        )
        .unwrap()
    else {
        panic!("a busy worker should leave the other admitted worker eligible");
    };
    assert_eq!(member.placement.realization, 1);
    pool.trigger(member).unwrap();
    pool.release(member).unwrap();
    assert_eq!(pool.population(), 0);

    ready.resources = vec![ResourceObservation {
        unreserved_units: 1,
        utilized_units: 0,
        sign_id: "sign/current".into(),
        ..busy
    }];
    assert!(matches!(
        pool.admit_new_operation(
            "request/fresh".into(),
            key(2),
            &[ready],
            "sign/fresh".into()
        ),
        Ok(SharedPoolAdmissionOutcome::Selected { .. })
    ));
}
