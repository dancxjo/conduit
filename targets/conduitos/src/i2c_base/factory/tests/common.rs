//! Inert authority and exact sealed-fore wrappers for native kernel fixtures.
use super::*;
use conduit_composite::*;
use conduit_plot::CompositeFrontTerminal;

pub(super) fn boundary(fragment: &PlanFragment) -> KernelCompositeBoundary {
    let mut boundary = KernelCompositeBoundary {
        input_fronts: vec![],
        output_fronts: vec![],
    };
    for fore in &fragment.fore_ports {
        let placement = fragment
            .placements
            .iter()
            .find(|gear| gear.placement_id == fore.placement_id)
            .unwrap();
        let ports = if fore.direction == PortDirection::Input {
            &placement.inputs
        } else {
            &placement.outputs
        };
        let mut port = ports
            .iter()
            .find(|port| port.port_id == fore.gear_port_id)
            .unwrap()
            .clone();
        port.port_id = fore.front_port_id.clone();
        let front = KernelCompositeFrontBinding {
            external_port: port,
            internal_child: fragment.host_id.clone(),
            internal_placement_id: fore.placement_id.clone(),
            internal_port_id: fore.gear_port_id.clone(),
            terminal: CompositeFrontTerminal::Independent,
        };
        if fore.direction == PortDirection::Input {
            boundary.input_fronts.push(front);
        } else {
            boundary.output_fronts.push(front);
        }
    }
    boundary
}

// Fixture authority: never used by native production admission.
pub(super) fn possession(
    scope: BaseCapabilityScope,
) -> (
    BaseCapabilityTable,
    BaseCapabilityHandle,
    BaseOperationClaim,
) {
    let authority = BaseCapabilityAuthority {
        grant: AuthorityGrant {
            grant_id: scope.authority_grant_id.clone(),
            contract_id: scope.authority_contract_id.clone(),
            host_call_contract_id: scope.operation_contract_id.clone(),
            subject_kind: scope.subject_kind.clone(),
            host_id: scope.host_id.clone(),
            boot_id: scope.boot_id.clone(),
            capability_id: scope.capability_id.clone(),
        },
        base_instance_id: scope.base_instance_id.clone(),
        base_provider_generation: scope.base_provider_generation,
        resource_pool_id: scope.resource_pool_id.clone(),
        resource_generation_id: scope.resource_generation_id.clone(),
        operation_contract_id: scope.operation_contract_id.clone(),
        envelope_id: scope.envelope_id.clone(),
        maximum_parameter_bytes: scope.maximum_parameter_bytes,
        maximum_result_bytes: scope.maximum_result_bytes,
        maximum_work_units: scope.maximum_work_units,
        maximum_in_flight: 1,
        maximum_operations: scope.maximum_operations,
    };
    let claim = BaseOperationClaim {
        host_id: scope.host_id.clone(),
        boot_id: scope.boot_id.clone(),
        base_instance_id: scope.base_instance_id.clone(),
        base_provider_generation: scope.base_provider_generation,
        plan_id: scope.plan_id.clone(),
        active_play_id: scope.active_play_id.clone(),
        implementation_id: scope.implementation_id.clone(),
        operation_contract_id: scope.operation_contract_id.clone(),
        subject_kind: scope.subject_kind.clone(),
        resource_pool_id: scope.resource_pool_id.clone(),
        resource_generation_id: scope.resource_generation_id.clone(),
        envelope_id: scope.envelope_id.clone(),
        parameter_bytes: I2C_MAXIMUM_BYTES,
        work_units: 1,
    };
    let mut table = BaseCapabilityTable::new(
        scope.host_id.clone(),
        scope.boot_id.clone(),
        scope.base_instance_id.clone(),
        scope.base_provider_generation,
        [7; 32],
        1,
    )
    .unwrap();
    let handle = table
        .issue(CapabilityIssueRequest { scope, authority })
        .unwrap();

    (table, handle, claim)
}

pub(super) fn prepare_bus<P: I2cProvider + 'static>(
    source: crate::protocol_source::PreparedProtocolEntry,
    bus: P,
    maximum_operations: u32,
) -> crate::protocol_play::PreparedProtocolPlay<P> {
    let id = I2cNativeIdentity {
        host_id: "fixture/ht16k33".into(),
        boot_id: "fixture/ht16k33-boot".into(),
        base_id: "fixture/i2c".into(),
        provider_instance_id: "fixture/i2c-owner".into(),
        provider_generation: 1,
        resource_pool_id: "fixture/i2c-pool".into(),
        resource_generation_id: ResourceGenerationId("fixture/i2c-generation".into()),
        envelope_id: "fixture/i2c-envelope".into(),
        artifact_id: "fixture/i2c-artifact".into(),
    };
    // SAFETY: inert, exclusively retained CPU bus. No hardware is accessible.
    let ready = unsafe {
        ReadyI2cBase::new(
            id.clone(),
            I2cAttachment {
                generation: 1,
                minimum_address: 0x70,
                maximum_address: 0x77,
                resource_bytes: 32,
            },
            bus,
        )
    }
    .unwrap();
    let mut host = HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: id.host_id.clone(),
        boot_id: id.boot_id.clone(),
        offer_generation: OfferGeneration(1),
        profile: "fixture/protocol".into(),
        bases: vec![],
        resources: vec![],
        capabilities: vec![],
        planner_capabilities: vec![],
    };
    ready
        .append_to_advertisement(&mut host, &I2cContract::prepare().unwrap())
        .unwrap();
    source.publish_pure_backs(&mut host).unwrap();
    let grants = [AuthorityGrant {
        grant_id: "fixture/i2c-grant".into(),
        contract_id: I2C_AUTHORITY.into(),
        host_call_contract_id: I2C_CALL.into(),
        subject_kind: "machine/i2c/transact".into(),
        host_id: id.host_id.clone(),
        boot_id: id.boot_id.clone(),
        capability_id: I2C_IMPLEMENTATION.into(),
    }];
    let hosts = [host];
    let placements = source.placements(&hosts).unwrap();
    let artifact = source
        .plan(
            &hosts,
            &placements,
            &[BaseImplementationId::from("conduit.base/local@1")],
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: 4096,
                authority_grants: &grants,
                protected_resource_grants: &[],
                line_offers: &[],
            },
        )
        .unwrap();
    let (definition, operations) = artifact.into_preparation_parts();
    let plan = &definition.internal_plan;
    let active = bind_active_play(&plan.plan_id, &id.host_id, &id.boot_id, 0);
    assert_eq!(
        plan.fragments
            .iter()
            .flat_map(|f| &f.placements)
            .filter(|g| g.implementation_id.as_str() == I2C_IMPLEMENTATION)
            .count(),
        1
    );
    let gear = plan.fragments[0]
        .placements
        .iter()
        .find(|p| p.implementation_id.as_str() == I2C_IMPLEMENTATION)
        .unwrap();
    let (table, handle, claim) = possession(BaseCapabilityScope {
        host_id: id.host_id,
        boot_id: id.boot_id,
        base_instance_id: id.provider_instance_id,
        base_provider_generation: 1,
        plan_id: plan.plan_id.clone(),
        active_play_id: active.active_play_id,
        authority_grant_id: grants[0].grant_id.clone(),
        authority_contract_id: I2C_AUTHORITY.into(),
        capability_id: gear.capability_id.clone(),
        implementation_id: gear.implementation_id.clone(),
        operation_contract_id: I2C_CALL.into(),
        subject_kind: gear.kind_id.clone(),
        resource_pool_id: id.resource_pool_id,
        resource_generation_id: id.resource_generation_id,
        envelope_id: id.envelope_id,
        maximum_parameter_bytes: I2C_MAXIMUM_BYTES,
        maximum_result_bytes: I2C_MAXIMUM_BYTES,
        maximum_work_units: 1,
        maximum_in_flight: 1,
        maximum_operations: maximum_operations,
    });
    crate::protocol_play::PreparedProtocolPlay::prepare_with_operations(
        definition, ready, table, handle, claim, operations,
    )
    .unwrap()
}
