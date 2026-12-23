//! Exercise the installed producer and the receipt-backed Fold child pool.
use conduit_composite::{
    BoundedActivationHost, BoundedFoldActivationHost, BoundedFoldAdmission, BoundedFoldState,
    PreparedPlannedActivationComposite,
};
use conduit_core::*;
use conduit_planner::{
    checked_connection_value_bytes, default_expanded_placements,
    plan_expanded_authoring_with_activations_and_connection_limits,
    plan_expanded_authoring_with_connection_limits, ConnectionEndpoints, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    CanonicalBackCatalog, CheckedSyntaxDocument, ExpandedAuthoringPlot, PortableExpressionProgram,
    PreparedPortableExpressionEvaluator, ProfileCatalog,
};
use conduit_std_host::flow_activation::{
    install_planned_activation, standard_child_registry, PreparedValuePairFactory,
    StdActivationHost,
};
use conduit_std_host::{
    ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter, StdHost, TimerAdapter,
};
use std::collections::BTreeMap;

pub fn prepare_fold(
    checked: &CheckedSyntaxDocument,
    profiles: &ProfileCatalog,
    authored: &ExpandedAuthoringPlot,
    combine: &ExpandedAuthoringPlot,
    mut advertisement: HostAdvertisement,
    pair: PreparedValuePairFactory,
) -> BoundedFoldActivationHost {
    let connection_bytes = pair.offer().limits.max_queue_bytes;
    advertisement.capabilities.push(pair.offer().clone());
    let mut registry = standard_child_registry().unwrap();
    registry.install(pair).unwrap();
    prepare_activation(
        checked,
        profiles,
        authored,
        combine,
        advertisement,
        registry,
        connection_bytes,
    )
    .into_fold()
    .unwrap()
}

#[allow(dead_code)]
pub fn prepare_each(
    checked: &CheckedSyntaxDocument,
    profiles: &ProfileCatalog,
    authored: &ExpandedAuthoringPlot,
    child: &ExpandedAuthoringPlot,
    advertisement: HostAdvertisement,
    connection_bytes: u32,
) -> BoundedActivationHost {
    prepare_activation(
        checked,
        profiles,
        authored,
        child,
        advertisement,
        standard_child_registry().unwrap(),
        connection_bytes,
    )
    .into_unary()
    .unwrap()
}

fn prepare_activation(
    checked: &CheckedSyntaxDocument,
    profiles: &ProfileCatalog,
    authored: &ExpandedAuthoringPlot,
    child: &ExpandedAuthoringPlot,
    advertisement: HostAdvertisement,
    registry: conduit_composite::KernelOperationRegistry,
    connection_bytes: u32,
) -> PreparedPlannedActivationComposite {
    let plan = plan_numeric_activations(
        checked,
        profiles,
        authored,
        &[child],
        advertisement,
        connection_bytes,
    );
    let [planned] = plan.activations.as_slice() else {
        panic!("one exact activation");
    };
    let activation_id = match planned {
        PlannedActivationEntry::Fold(fold) => &fold.activation_id,
        PlannedActivationEntry::Unary(each) => &each.activation_id,
        PlannedActivationEntry::Scan(_) => panic!("numeric collection activation"),
    };
    let fragment = &plan.fragments[0];
    let mut activation_host = StdActivationHost::new(
        PreparationHostIdentity {
            host_id: fragment.host_id.clone(),
            boot_id: fragment.boot_id.clone(),
            offer_generation: fragment.offer_generation,
        },
        registry,
    );
    let mut prepared = prepare_plan_on_hosts(&plan, &mut [&mut activation_host]).unwrap();
    install_planned_activation(&plan, &mut prepared, activation_id, &mut activation_host).unwrap()
}

pub fn plan_numeric_activations(
    checked: &CheckedSyntaxDocument,
    profiles: &ProfileCatalog,
    authored: &ExpandedAuthoringPlot,
    children: &[&ExpandedAuthoringPlot],
    mut advertisement: HostAdvertisement,
    connection_bytes: u32,
) -> Plan {
    for gear in children
        .iter()
        .flat_map(|plot| &plot.expanded.gears)
        .chain(&authored.expanded.gears)
    {
        if gear.kind_contract_revision.as_str() != "conduitese/pure-expression-operation@1" {
            continue;
        }
        let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
            panic!("authored arithmetic");
        };
        let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
        let offer = conduit_std_offers::pure_expression_local_offer(&program).unwrap();
        if !advertisement
            .capabilities
            .iter()
            .any(|known| known.capability_id == offer.capability_id)
        {
            advertisement.capabilities.push(offer);
        }
    }
    // Drive the checked coordinator through the receipt-backed composite
    // API. This offer only names the test boundary around that API.
    for activation in &authored.expanded.activations {
        let owner = authored
            .expanded
            .gears
            .iter()
            .find(|gear| gear.gear_id == activation.owner_gear_id)
            .unwrap();
        let coordinator = Kind {
            kind_id: owner.kind_id.clone(),
            kind_contract_revision: owner.kind_contract_revision.clone(),
            startup_parameters: owner.startup_parameters.clone(),
            shorthand: owner.shorthand.clone(),
            inputs: owner.inputs.clone(),
            outputs: owner.outputs.clone(),
            configuration: vec![],
            semantic_laws: owner.semantic_contract.laws.clone(),
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 4,
                max_queue_bytes: connection_bytes,
            },
        };
        advertisement.capabilities.push(
            BackOfferBuilder::new(
                coordinator,
                Back {
                    capability_id: format!("fixture/{}", owner.kind_id.as_str()).into(),
                    execution_profile_id: "fixture/numeric-activation@1".into(),
                    implementation_id: format!(
                        "fixture/numeric-activation/{}",
                        owner.kind_id.as_str()
                    )
                    .into(),
                    artifact_id: "fixture/numeric-activation@1".into(),
                    host_calls: vec![],
                    resource_requirements: vec![],
                    authority_requirements: vec![],
                },
            )
            .build(),
        );
    }
    let hosts = [advertisement];
    let placements = default_expanded_placements(&authored.expanded, &hosts).unwrap();
    plan_expanded_authoring_with_activations_and_connection_limits(
        checked,
        authored,
        profiles,
        &CanonicalBackCatalog::new(),
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        options(connection_bytes),
        &connection_limits(authored, connection_bytes),
        &boundaries(authored),
    )
    .unwrap()
}

pub fn run_producer(
    authored: &ExpandedAuthoringPlot,
    offers: Vec<CapabilityOffer>,
    connection_bytes: u32,
    inputs: &[ExternalForeInput],
) -> Vec<ExternalForeDelivery> {
    run_producer_with_plan(authored, offers, connection_bytes, inputs).1
}

pub fn run_producer_with_plan(
    authored: &ExpandedAuthoringPlot,
    offers: Vec<CapabilityOffer>,
    connection_bytes: u32,
    inputs: &[ExternalForeInput],
) -> (Plan, Vec<ExternalForeDelivery>) {
    let mut advertisement = StdHost::new().advertisement().clone();
    advertisement.capabilities.extend(offers);
    let mut host = StdHost::from_advertisement(advertisement.clone()).unwrap();
    let hosts = [advertisement];
    let placements = default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let plan = plan_expanded_authoring_with_connection_limits(
        authored,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        options(connection_bytes),
        &connection_limits(authored, connection_bytes),
        &boundaries(authored),
    )
    .unwrap();
    let mut outputs = Outputs(Vec::new());
    host.run_external_plot_to(
        plan.fragments[0].clone(),
        inputs,
        &mut outputs,
        &mut std::io::sink(),
        &mut NoTimer,
    )
    .unwrap();
    (plan, outputs.0)
}

#[allow(dead_code)]
pub fn finish_fold(fold: BoundedFoldActivationHost, outputs: Vec<ExternalForeDelivery>) -> i64 {
    let value = finish_fold_value(fold, outputs);
    i64::from_le_bytes(value.encoded.as_slice().try_into().unwrap())
}

pub fn finish_fold_value(
    mut fold: BoundedFoldActivationHost,
    outputs: Vec<ExternalForeDelivery>,
) -> ValuePayload {
    for output in outputs {
        let item = ValuePayload {
            value_kind: output.value_kind.clone(),
            encoded: output.bytes.to_vec(),
        };
        assert_eq!(fold.admit(&item).unwrap(), BoundedFoldAdmission::Accepted);
        assert!((0..256).any(|_| matches!(fold.step().unwrap(), BoundedFoldState::Idle)));
    }
    assert!(fold.final_value().unwrap().is_none());
    fold.close_input().unwrap();
    let value = fold.final_value().unwrap().unwrap();
    assert!(fold.final_value().unwrap().is_none());
    value
}

fn options(bytes: u32) -> PlanningOptions<'static> {
    static BASES: BTreeMap<(GearId, GearId), BaseImplementationId> = BTreeMap::new();
    static LINES: BTreeMap<(GearId, GearId), Vec<LineId>> = BTreeMap::new();
    PlanningOptions {
        connection_bases: &BASES,
        line_candidates: &LINES,
        connection_item_capacity: 1,
        connection_byte_capacity: bytes,
        authority_grants: &[],
        protected_resource_grants: &[],
        line_offers: &[],
    }
}

fn connection_limits(
    authored: &ExpandedAuthoringPlot,
    connection_bytes: u32,
) -> BTreeMap<ConnectionEndpoints, ConnectionQueueLimits> {
    authored
        .expanded
        .connections
        .iter()
        .map(|edge| {
            let gear = |id: &GearId| {
                authored
                    .expanded
                    .gears
                    .iter()
                    .find(|gear| &gear.gear_id == id)
                    .unwrap()
                    .checked_front()
            };
            let bytes = checked_connection_value_bytes(
                &gear(&edge.source_gear_id),
                &edge.source_port_id,
                &gear(&edge.sink_gear_id),
                &edge.sink_port_id,
                edge.track,
            )
            .unwrap_or(connection_bytes);
            (
                (
                    edge.source_gear_id.clone(),
                    edge.source_port_id.clone(),
                    edge.sink_gear_id.clone(),
                    edge.sink_port_id.clone(),
                ),
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: bytes.max(1),
                },
            )
        })
        .collect()
}

fn boundaries(
    authored: &ExpandedAuthoringPlot,
) -> BTreeMap<ForeBoundaryKey, ConnectionQueueLimits> {
    authored
        .front
        .inputs()
        .iter()
        .chain(authored.front.outputs())
        .map(|port| {
            let bound = authored
                .front
                .value_contracts()
                .iter()
                .find(|entry| match &entry.location {
                    FrontValueLocation::Input(id) => {
                        port.direction == PortDirection::Input && id == &port.port_id
                    }
                    FrontValueLocation::Output(id) => {
                        port.direction == PortDirection::Output && id == &port.port_id
                    }
                    _ => false,
                })
                .unwrap()
                .contract
                .maximum_bytes;
            (
                ForeBoundaryKey {
                    direction: port.direction,
                    front_port_id: port.port_id.clone(),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: bound,
                },
            )
        })
        .collect()
}

struct NoTimer;

impl TimerAdapter for NoTimer {
    fn wait(&mut self, _: std::time::Duration) {
        panic!("finite arithmetic has no timer");
    }
}

struct Outputs(Vec<ExternalForeDelivery>);

impl ExternalForeOutputAdapter for Outputs {
    fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
        self.0.push(output);
        Ok(())
    }
}

#[allow(dead_code)]
pub fn evaluate_result(
    authored: &ExpandedAuthoringPlot,
    source_plot: &str,
    value: &ValuePayload,
) -> StructuredInfoValue {
    let finalize_id = &authored
        .expanded
        .provenance
        .iter()
        .find(|provenance| provenance.source_plot == source_plot)
        .unwrap()
        .gear_id;
    let finalize = authored
        .expanded
        .gears
        .iter()
        .find(|gear| gear.gear_id.as_str() == finalize_id)
        .unwrap();
    let ConfigurationValue::Text(encoded) = &finalize.configuration[0].value else {
        panic!("authored final expression");
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    let mut evaluator = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    let bytes = evaluator.evaluate(&value.encoded).unwrap();
    StructuredInfoValue::from_canonical_bytes(bytes).unwrap()
}

#[allow(dead_code)]
pub fn encode_vector(
    vector: &StructuredInfoType,
    element: &StructuredInfoType,
    values: &[f32],
) -> Vec<u8> {
    let items = values
        .iter()
        .map(|value| {
            StructuredInfoValue::leaf(element.clone(), value.to_le_bytes().to_vec()).unwrap()
        })
        .collect();
    let value = if let StructuredInfoTypeShape::Nominal { representation, .. } = vector.shape() {
        let payload = StructuredInfoValue::collection(representation.clone(), items).unwrap();
        StructuredInfoValue::nominal(vector.clone(), payload).unwrap()
    } else {
        StructuredInfoValue::collection(vector.clone(), items).unwrap()
    };
    value.canonical_bytes().unwrap()
}
