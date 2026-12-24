//! Replay a retained qualified Value from its checked Source and incoming Cord.

use super::{Inventory, Route, Target};
use conduit_core::{
    ConfigurationValue, ConnectionTrack, ExactNumericWork, FrontValueLocation, PlanFragment,
    PlannedGear, PortTemporal, Quantity, ValueConstraint,
};
use conduit_plot::{ExpandedCanonicalPlot, PortableExpressionOperation, PortableExpressionProgram};
use conduit_std_host::numerical_fore::{PreparedQualifiedReplay, QualifiedRecordRefusal};
use std::fmt::Write;

pub(super) fn render(
    inventory: &Inventory<'_>,
    fragment: &PlanFragment,
    text: &mut String,
) -> Result<(), String> {
    let schema = conduit_semantic_catalog::qualified_near_quantity_type();
    let kind = schema.profile().map_err(|e| format!("{e:?}"))?;
    let qualified = inventory.routes.iter().filter(|route| {
        route.track == ConnectionTrack::Payload && &route.kind == kind.value_kind()
    });
    if qualified.clone().next().is_none() {
        return Ok(());
    }
    if inventory.gap.is_some() {
        return Err("qualified replay requires complete routed retention".into());
    }
    let source = crate::plot_source::parse(&inventory.source)?.expand_entry()?;
    if source.source_document_id != fragment.source_document_id
        || source.checked_plot_id != fragment.checked_plot_id
        || source.expanded_plot_id != fragment.expanded_plot_id
    {
        return Err("qualified replay Source identities differ from the sealed fragment".into());
    }
    writeln!(
        text,
        "qualified checked {} expanded {}",
        source.checked_plot_id.as_str(),
        source.expanded_plot_id.as_str()
    )
    .unwrap();
    for route in qualified {
        replay(inventory, fragment, &source, route, text)?;
    }
    Ok(())
}

fn program(
    source: &ExpandedCanonicalPlot,
    placement: &PlannedGear,
) -> Result<PortableExpressionProgram, String> {
    let gear = source
        .gears
        .iter()
        .find(|gear| gear.gear_id == placement.gear_id && gear.kind_id == placement.kind_id)
        .ok_or("qualified producer is absent from checked Source")?;
    let [entry] = gear.configuration.as_slice() else {
        return Err("qualified Source has no exact program".into());
    };
    let ("program", ConfigurationValue::Text(encoded)) = (entry.key.as_str(), &entry.value) else {
        return Err("qualified Source program is malformed".into());
    };
    PortableExpressionProgram::from_canonical_hex(encoded).map_err(|e| format!("{e:?}"))
}

fn consumer_limit(
    fragment: &PlanFragment,
    route: &Route<'_>,
    program: &PortableExpressionProgram,
) -> Result<Quantity, String> {
    let PortableExpressionOperation::QualifiedQuantity { output, .. } = &program.root.operation
    else {
        return Err("retained qualified route has no computed Source program".into());
    };
    let contract = match &route.target {
        Target::OutputFore(_) => output,
        Target::Cord(id) => {
            let cord = fragment
                .connections
                .iter()
                .find(|cord| &cord.connection_id == id && cord.temporal == PortTemporal::Value)
                .ok_or("qualified route has no sealed Value Cord")?;
            let sink = fragment
                .placements
                .iter()
                .find(|gear| gear.placement_id == cord.sink_placement_id)
                .ok_or("qualified route consumer is absent")?;
            &sink
                .semantic_contract
                .value_contracts()
                .iter()
                .find(|entry| {
                    entry.location == FrontValueLocation::Input(cord.sink_port_id.clone())
                })
                .ok_or("qualified route consumer has no checked tolerance")?
                .contract
        }
    };
    let [ValueConstraint::NearQuantity { limit, .. }] = contract.constraints.as_slice() else {
        return Err("qualified route consumer has no single Near tolerance".into());
    };
    Ok(**limit)
}

fn replay(
    inventory: &Inventory<'_>,
    fragment: &PlanFragment,
    source: &ExpandedCanonicalPlot,
    route: &Route<'_>,
    text: &mut String,
) -> Result<(), String> {
    let producer = fragment
        .placements
        .iter()
        .find(|gear| gear.placement_id == route.producer)
        .ok_or("qualified producer is absent from the fragment")?;
    let [port] = producer.inputs.as_slice() else {
        return Err("qualified producer must have one input".into());
    };
    let mut inputs = fragment.connections.iter().filter(|cord| {
        cord.sink_placement_id == producer.placement_id
            && cord.sink_port_id == port.port_id
            && cord.track == ConnectionTrack::Payload
            && cord.temporal == PortTemporal::Value
    });
    let input = inputs
        .next()
        .ok_or("qualified producer has no incoming Value Cord")?;
    if inputs.next().is_some() {
        return Err("qualified producer has ambiguous incoming Value Cords".into());
    }
    let mut frames = inventory.routes.iter().filter(
        |candidate| matches!(&candidate.target, Target::Cord(id) if id == &input.connection_id),
    );
    let frame = frames
        .next()
        .ok_or("qualified producer input was not retained")?;
    if frames.next().is_some() || frame.kernel_sequence >= route.kernel_sequence {
        return Err("qualified producer input is ambiguous or out of order".into());
    }
    let program = program(source, producer)?;
    let mut verifier = PreparedQualifiedReplay::for_placement(producer, &program)?;
    let limit = consumer_limit(fragment, route, &program)?;
    let mut work = ExactNumericWork::new(PreparedQualifiedReplay::work_per_record());
    match verifier.verify(&route.bytes, &frame.bytes, limit, &mut work) {
        Ok(target) => {
            let incoming = conduit_core::validate_canonical_structured_value(&frame.bytes)
                .map_err(|error| format!("qualified incoming record: {error:?}"))?;
            let representation = incoming
                .record_field("representation")
                .map_err(|error| format!("qualified incoming representation: {error:?}"))?
                .ok_or("qualified incoming frame has no representation")?
                .variant_tag()
                .map_err(|error| format!("qualified incoming variant: {error:?}"))?;
            writeln!(
                text,
                "verified qualified replay input Sign {} Cord {} representation {} output Sign {} {:?} binary64 {:016x}",
                frame.kernel_sequence,
                input.connection_id.as_str(),
                representation,
                route.kernel_sequence,
                route.target,
                target.coordinate().bits()
            )
        }

        Err(QualifiedRecordRefusal::InsufficientTolerance) => writeln!(
            text,
            "qualified replay refused consumer tolerance input Sign {} Cord {} output Sign {} {:?}",
            frame.kernel_sequence,
            input.connection_id.as_str(),
            route.kernel_sequence,
            route.target
        ),
        Err(error) => return Err(format!("qualified route replay refused: {error:?}")),
    }
    .map_err(|e| e.to_string())
}
