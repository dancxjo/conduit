use conduit_core::{
    kind_id, ArchitectureBaseId, ArchitectureBaseKind, ArtifactId, AuthorityContractId,
    AuthorityGrant, AuthorityGrantId, BootId, CapabilityId, CapabilityLimits, CapabilityOffer,
    ComputePoolContract, ComputeRequirement, ComputeServiceGuarantee, ExecutionProfileId,
    HostAdvertisement, HostCallContractId, HostId, HostProfileId, ImplementationId, KindIdentity,
    OfferGeneration, PlannerCapabilityOffer, PlannerLimits, PlannerProfileId, PoolMemberLimits,
    ResourceClassId, ResourceOffer, ResourcePoolId, ResourceRequirement, SharedPoolId,
    PROTOCOL_VERSION, SHARED_POOL_ADMIT_AUTHORITY_CONTRACT, SHARED_POOL_ADMIT_HOST_CALL_CONTRACT,
    SHARED_POOL_AUTHORITY_SUBJECT_KIND,
};
use conduit_planner::{
    default_expanded_placements, plan_expanded_canonical_with_shared_pools, PlanningOptions,
    SharedPoolPlanningRequirement,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot, parse_syntax_document, KindProjection,
    KindSignature, ProfileCatalog, StartupCatalog, StartupParameterSignature,
};
use std::collections::{BTreeMap, BTreeSet};

const SOURCE: &str = "plot chat/peer (\n recv: ChatMessage...| >> send: ChatMessage...|\n) {\n}\n\nplot consumer (\n members: Pool\n) {\n use: flow/pool-observe(members)\n}\n\nplot room {\n pool peers: chat/peer(size = 2)\n left: consumer(peers)\n right: consumer(peers)\n}\n";

fn peer_front() -> conduit_core::CheckedFront {
    let checked =
        check_syntax_document(&parse_syntax_document(SOURCE), &startup_with_observe()).unwrap();
    checked
        .plots
        .iter()
        .find(|plot| plot.name == "chat/peer")
        .unwrap()
        .checked_front()
}

fn startup_with_observe() -> StartupCatalog {
    let mut startup = StartupCatalog::new();
    startup
        .insert_value_kind_alias("ChatMessage", kind_id("chat/message@1"))
        .unwrap();
    startup
        .insert(KindSignature {
            kind: "flow/pool-observe".into(),
            startup_parameters: vec![StartupParameterSignature {
                name: "members".into(),
                value_type: "Pool".into(),
                default: None,
            }],
        })
        .unwrap();
    startup
}

fn expanded() -> conduit_plot::ExpandedCanonicalPlot {
    let (checked, profile) = checked_room();
    expand_canonical_plot(&checked, "room", &profile).unwrap()
}
fn checked_room() -> (conduit_plot::CheckedSyntaxDocument, ProfileCatalog) {
    let startup = startup_with_observe();
    let mut profile = ProfileCatalog::new();
    profile
        .insert(KindProjection {
            kind_id: kind_id("flow/pool-observe"),
            kind_contract_revision: KindIdentity::from("flow/pool-observe@1"),
            inputs: vec![],
            outputs: vec![],
            configuration: vec![],
        })
        .unwrap();
    let checked = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
    (checked, profile)
}

fn offer_from_front(
    capability: &str,
    kind: &str,
    front: &conduit_core::CheckedFront,
    maximum: u16,
) -> CapabilityOffer {
    conduit_core::capability_offer_from_parts! {
        semantic_contract: Default::default(),
        startup_parameters: front.startup_parameters().to_vec(),
        shorthand: front
            .shorthand()
            .map(|(input, output)| (input.clone(), output.clone())),
        capability_id: CapabilityId::from(capability),
        kind_id: kind_id(kind),
        kind_contract_revision: KindIdentity::from(if kind == "flow/pool-observe" {
            "flow/pool-observe@1".to_string()
        } else {
            format!("{kind}@9")
        }),
        implementation: conduit_core::ImplementationOffer {
            execution_profile_id: ExecutionProfileId::from("browser/hosted@1"),
            implementation_id: ImplementationId::from(format!("implementation/{capability}")),
            artifact_id: ArtifactId::from(format!("artifact/{capability}")),
        },
        inputs: front.inputs().to_vec(),
        outputs: front.outputs().to_vec(),
        host_calls: vec![],
        resource_requirements: vec![],
        authority_requirements: vec![],
        limits: CapabilityLimits {
            max_active_instances: maximum,
            max_queue_items: 4,
            max_queue_bytes: 1_024,
        },
    }
}

fn host(plot: &conduit_plot::ExpandedCanonicalPlot) -> HostAdvertisement {
    let observe = plot.gears.first().expect("expanded room has observers");
    HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: HostId::from("browser"),
        boot_id: BootId::from("browser-boot"),
        offer_generation: OfferGeneration(1),
        profile: HostProfileId::from("browser-profile"),
        bases: vec![],
        resources: vec![],
        capabilities: vec![
            offer_from_front(
                "browser/pool-observe",
                "flow/pool-observe",
                &observe.checked_front(),
                2,
            ),
            offer_from_front(
                "browser/renamed-peer",
                "renamed/browser-peer",
                &peer_front(),
                2,
            ),
        ],
        planner_capabilities: vec![PlannerCapabilityOffer {
            profile_id: PlannerProfileId::from("test/planner"),
            limits: PlannerLimits {
                maximum_host_advertisements: 4,
                maximum_gears: 8,
                maximum_connections: 8,
                maximum_authority_grants: 8,
                maximum_protected_resource_grants: 0,
                maximum_line_offers: 0,
            },
        }],
    }
}

fn authority() -> AuthorityGrant {
    AuthorityGrant {
        grant_id: AuthorityGrantId::from("grant/room-admission"),
        contract_id: AuthorityContractId::from(SHARED_POOL_ADMIT_AUTHORITY_CONTRACT),
        host_call_contract_id: HostCallContractId::from(SHARED_POOL_ADMIT_HOST_CALL_CONTRACT),
        subject_kind: kind_id(SHARED_POOL_AUTHORITY_SUBJECT_KIND),
        host_id: HostId::from("browser"),
        boot_id: BootId::from("browser-boot"),
        capability_id: CapabilityId::from("browser/pool-observe"),
    }
}

fn requirements() -> BTreeMap<SharedPoolId, SharedPoolPlanningRequirement> {
    BTreeMap::from([(
        SharedPoolId::from("room/peers"),
        SharedPoolPlanningRequirement {
            member_limits: PoolMemberLimits {
                queue_item_capacity: 4,
                queue_byte_capacity: 1_024,
                sign_item_capacity: 16,
                sign_byte_capacity: 2_048,
            },
            admission_authority: authority(),
            member_sessions_required: false,
        },
    )])
}

#[test]
fn canonical_pool_is_explicitly_structural_and_seals_exact_members_and_authority() {
    use conduit_plot::semantic_effects::{EffectInferenceRefusal, SelectedOrigin};
    let (document, mut profile) = checked_room();
    let plot = expand_canonical_plot(&document, "room", &profile).unwrap();
    let mut host = host(&plot);
    let member = &mut host.capabilities[1];
    let mut laws = conduit_plot::pure_expression_semantic_laws();
    laws[0] = conduit_core::KindSemanticLaw::ExternalEffects(
        conduit_core::ExternalEffectBehavior::Observable,
    );
    let kind = conduit_core::Kind {
        kind_id: member.kind_id.clone(),
        kind_contract_revision: member.kind_contract_revision.clone(),
        startup_parameters: member.startup_parameters.clone(),
        shorthand: member.shorthand.clone(),
        inputs: member.inputs.clone(),
        outputs: member.outputs.clone(),
        configuration: vec![],
        semantic_laws: laws,
        limits: member.limits.clone(),
    };
    member.semantic_contract = kind.semantic_contract();
    profile.insert_kind(kind).unwrap();
    let placements = default_expanded_placements(&plot, std::slice::from_ref(&host)).unwrap();
    let plan = plan_expanded_canonical_with_shared_pools(
        &plot,
        std::slice::from_ref(&host),
        &placements,
        &[conduit_core::BaseImplementationId::from(
            "conduit.base/local@1",
        )],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 4,
            connection_byte_capacity: 1_024,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &requirements(),
    )
    .unwrap();
    assert!(conduit_core::verify_plan(&plan));
    let pool = &plan.fragments[0].shared_pools[0];
    let inspect = |advertisement: &HostAdvertisement| {
        plot.infer_planned_effects(
            &document,
            &profile,
            &plan,
            std::slice::from_ref(advertisement),
            64,
        )
    };
    let effects = inspect(&host).unwrap();
    let row = effects
        .work()
        .iter()
        .find(|row| matches!(row.origin, SelectedOrigin::Pool(..)))
        .unwrap();
    assert_eq!(row.plan.plan_id, plan.plan_id);
    assert_eq!(
        row.knowledge,
        host.capabilities[1].semantic_contract.work_knowledge()
    );
    assert_eq!(
        row.knowledge.complete().unwrap().require_pure_expression(),
        Err(conduit_core::PureExpressionRefusal::ExternalEffect)
    );
    assert!(
        matches!(row.require_pure_expression(), Err(EffectInferenceRefusal::PoolFact {
        pool: id, capability, refusal: conduit_core::PureExpressionRefusal::ExternalEffect
    }) if id == pool.pool_id.as_str() && capability == "browser/renamed-peer")
    );
    let mut forged = host.clone();
    forged.capabilities[1].semantic_contract.laws = conduit_plot::pure_expression_semantic_laws();
    assert!(
        matches!(inspect(&forged),Err(EffectInferenceRefusal::UnresolvedPool(id)) if id == pool.pool_id.as_str())
    );
    let mut stale = host.clone();
    stale.offer_generation = OfferGeneration(2);
    assert!(matches!(
        inspect(&stale),
        Err(EffectInferenceRefusal::UnresolvedPool(_))
    ));
    assert_eq!(pool.maximum_members, 2);
    assert_eq!(pool.admission_authority.as_str(), "grant/room-admission");
    assert_eq!(pool.realization_envelope[0].member_capacity, 2);
    assert_eq!(
        pool.realization_envelope[0].offer_generation,
        OfferGeneration(1)
    );
    assert_eq!(
        pool.realization_envelope[0].capability_id.as_str(),
        "browser/renamed-peer"
    );
    assert_eq!(
        pool.realization_envelope[0].implementation_id.as_str(),
        "implementation/browser/renamed-peer"
    );
    assert_eq!(
        pool.selection_policy,
        conduit_core::SharedPoolSelectionPolicy::MoreUnreservedThenLessUtilizedThenPlanOrder
    );
    assert_eq!(pool.consumers.len(), 2);
    assert_eq!(
        pool.consumers
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .len(),
        2
    );
    let lowered = conduit_plan_lowering::lowering::lower_plan_fragment(&plan.fragments[0]).unwrap();
    assert_eq!(lowered.shared_pools.len(), 1);
    assert_eq!(lowered.shared_pools[0].pool.0, 0);
    assert_eq!(lowered.shared_pools[0].maximum_members, 2);
    assert_eq!(lowered.shared_pools[0].local_consumers.len(), 2);
    assert_eq!(lowered.shared_pools[0].realizations[0].member_capacity, 2);
    assert_eq!(
        lowered.shared_pools[0].realizations[0].offer_generation,
        OfferGeneration(1)
    );
}

#[test]
fn shared_pool_preserves_each_workers_selected_compute_entitlement() {
    let plot = expanded();
    let mut host = host(&plot);
    host.capabilities[1].resource_requirements = vec![ResourceRequirement {
        class_id: ResourceClassId::from("resource/compute"),
        units: 2,
        protected_role: None,
        compute: Some(ComputeRequirement {
            minimum_lanes: 2,
            preferred_lanes: 3,
            maximum_lanes: 4,
            minimum_service_guarantee: ComputeServiceGuarantee::Reserved,
            topology: None,
        }),
        content: None,
    }];
    host.resources = vec![ResourceOffer {
        pool_id: ResourcePoolId::from("pool/compute"),
        class_id: ResourceClassId::from("resource/compute"),
        capacity_units: 8,
        compute: Some(ComputePoolContract {
            protected_preemption: None,
            service_guarantee: ComputeServiceGuarantee::Reserved,
            architecture_base_id: ArchitectureBaseId::from("hosted/cpu"),
            architecture_base_kind: ArchitectureBaseKind::HostedOs,
            topology_groups: vec![],
        }),
        content: None,
    }];
    let placements = default_expanded_placements(&plot, std::slice::from_ref(&host)).unwrap();
    let plan = plan_expanded_canonical_with_shared_pools(
        &plot,
        std::slice::from_ref(&host),
        &placements,
        &[conduit_core::BaseImplementationId::from(
            "conduit.base/local@1",
        )],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 4,
            connection_byte_capacity: 1_024,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &requirements(),
    )
    .unwrap();
    let binding = &plan.fragments[0].shared_pools[0].realization_envelope[0].resources[0];
    assert_eq!(binding.units, 3);
    let compute = binding.compute.as_ref().unwrap();
    assert_eq!(compute.selected_lanes, 3);
    assert_eq!(compute.service_guarantee, ComputeServiceGuarantee::Reserved);
    assert_eq!(compute.architecture_base_id.as_str(), "hosted/cpu");
}

#[test]
fn pool_planning_fails_when_front_capacity_or_authority_scope_is_not_exact() {
    let plot = expanded();
    let mut host = host(&plot);
    host.capabilities[1].limits.max_active_instances = 1;
    let placements = default_expanded_placements(&plot, std::slice::from_ref(&host)).unwrap();
    let options = PlanningOptions {
        connection_bases: &BTreeMap::new(),
        line_candidates: &BTreeMap::new(),
        connection_item_capacity: 4,
        connection_byte_capacity: 1_024,
        authority_grants: &[],
        protected_resource_grants: &[],
        line_offers: &[],
    };
    assert!(plan_expanded_canonical_with_shared_pools(
        &plot,
        std::slice::from_ref(&host),
        &placements,
        &[conduit_core::BaseImplementationId::from(
            "conduit.base/local@1"
        )],
        options,
        &requirements(),
    )
    .is_err());

    host.capabilities[1].limits.max_active_instances = 2;
    let mut wrong = requirements();
    wrong
        .get_mut(&SharedPoolId::from("room/peers"))
        .unwrap()
        .admission_authority
        .contract_id = AuthorityContractId::from("wrong/authority");
    assert!(plan_expanded_canonical_with_shared_pools(
        &plot,
        std::slice::from_ref(&host),
        &placements,
        &[conduit_core::BaseImplementationId::from(
            "conduit.base/local@1"
        )],
        options,
        &wrong,
    )
    .is_err());
}
