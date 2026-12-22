//! Prepare ordinary scans with the exact authored combine and production std Backs.
use conduit_composite::KernelOperationRegistry;
use conduit_core::*;
use conduit_plot::*;
use conduit_std_host::flow_activation::{
    standard_child_registry, value_scan_offer, PreparedValuePairFactory, PreparedValueScanFactory,
    StdActivationHost,
};
use std::collections::BTreeMap;

pub struct Fixture {
    pub plan: Plan,
    pub front: CheckedFront,
    pub registry: KernelOperationRegistry,
    pub ty: StructuredInfoType,
}

pub fn prepare(
    host: &HostAdvertisement,
    source: &str,
    state_type: &str,
    entry: &str,
    combine: &str,
    initial: &str,
) -> Fixture {
    let source = format!("{source}\nplot recurrence-fixture (\n >> commands: {state_type}...| <= 32768B\n frames: {state_type}...| <= 32768B >>\n) {{\n    scan: {entry}(initial = {initial})\n    commands >> scan.commands\n    scan.frames >> frames\n}}\n");
    prepare_plot(host, &source, state_type, "recurrence-fixture", combine)
}

pub fn prepare_plot(
    host: &HostAdvertisement,
    source: &str,
    state_type: &str,
    entry: &str,
    combine: &str,
) -> Fixture {
    let declarations = source
        .lines()
        .filter(|line| !line.starts_with("with "))
        .take_while(|line| !line.starts_with("plot "))
        .collect::<Vec<_>>()
        .join("\n");
    let checked = check_syntax_document(
        &parse_syntax_document(&declarations),
        &StartupCatalog::new(),
    )
    .unwrap();
    let ty = checked
        .native_types
        .iter()
        .find(|ty| ty.name == state_type)
        .unwrap()
        .value_type
        .clone();
    let contract =
        CheckedValueContract::new(ty.profile().unwrap().value_kind().clone(), 32768, vec![])
            .unwrap();
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_semantic_catalog::install_value_pair_kind(
        &contract,
        &ty,
        &contract,
        &ty,
        &mut startup,
        &mut profiles,
    )
    .unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let parent = expand_canonical_plot_for_authoring(&checked, entry, &profiles).unwrap();
    let child = expand_canonical_plot_for_authoring(&checked, combine, &profiles).unwrap();
    let activation = &parent.expanded.activations[0];
    let initial = activation.initial_accumulator_bytes.as_deref().unwrap();
    let maximum_items = activation.mode.maximum_items().unwrap();

    let pair = PreparedValuePairFactory::new(&contract, &ty, &contract, &ty).unwrap();
    let mut offers = vec![
        value_scan_offer(&contract, &contract, initial, maximum_items).unwrap(),
        pair.offer().clone(),
    ];
    for gear in child.expanded.gears.iter().chain(&parent.expanded.gears) {
        if gear.kind_contract_revision.as_str() != "conduitese/pure-expression-operation@1" {
            continue;
        }
        let ConfigurationValue::Text(program) = &gear.configuration[0].value else {
            panic!("recurrence expression");
        };
        let program = PortableExpressionProgram::from_canonical_hex(program).unwrap();
        let offer = match gear.inputs[0].temporal {
            PortTemporal::Value => conduit_std_offers::pure_expression_local_offer(&program),
            PortTemporal::Flow { closes: true } => {
                conduit_std_offers::pure_expression_local_flow_offer(&program)
            }
            temporal => panic!("unexpected recurrence expression temporal: {temporal:?}"),
        }
        .unwrap();
        if !offers
            .iter()
            .any(|known| known.capability_id == offer.capability_id)
        {
            offers.push(offer);
        }
    }
    let mut advertisement = host.clone();
    advertisement.capabilities = offers;
    let hosts = [advertisement];
    let placements =
        conduit_planner::default_expanded_placements(&parent.expanded, &hosts).unwrap();
    let boundaries = parent
        .front
        .inputs()
        .iter()
        .chain(parent.front.outputs())
        .map(|port| {
            (
                conduit_planner::ForeBoundaryKey {
                    direction: port.direction,
                    front_port_id: port.port_id.clone(),
                    track: ConnectionTrack::Payload,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: 32768,
                },
            )
        })
        .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_activations(
        &checked,
        &parent,
        &profiles,
        &CanonicalBackCatalog::new(),
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 32768,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    assert_eq!(plan.source_document_id, parent.expanded.source_document_id);
    let PlannedActivationEntry::Scan(scan) = &plan.activations[0] else {
        panic!("authored scan");
    };

    let mut child_registry = standard_child_registry().unwrap();
    child_registry.install(pair).unwrap();
    let fragment = &plan.fragments[0];
    let mut host = StdActivationHost::new(
        PreparationHostIdentity {
            host_id: fragment.host_id.clone(),
            boot_id: fragment.boot_id.clone(),
            offer_generation: fragment.offer_generation,
        },
        child_registry,
    );
    let mut prepared = prepare_plan_on_hosts(&plan, &mut [&mut host]).unwrap();
    let factory =
        PreparedValueScanFactory::prepare(&plan, &mut prepared, &scan.activation_id, &mut host)
            .unwrap();
    let mut registry = KernelOperationRegistry::new();
    registry.install(factory).unwrap();
    registry
        .install(conduit_std_host::flow_activation::LocalExpressionFactory)
        .unwrap();

    Fixture {
        plan,
        front: parent.front,
        registry,
        ty,
    }
}
