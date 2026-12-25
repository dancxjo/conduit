//! Verify that each original Value witness is a real local fan-out of the
//! exact Value feeding the corresponding selected enclosure producer.
use conduit_core::{
    ConnectionTrack, PlacementId, PlanFragment, PlannedConnection, PlannedGear, PortDirection,
    PortId, PortTemporal, MATHEMATICAL_VALUE_ID,
};

pub(super) fn enclosure_producers<'a>(
    fragment: &'a PlanFragment,
    comparison: &PlannedGear,
) -> Result<[&'a PlannedGear; 2], String> {
    let [left, left_source, right, right_source] = comparison.inputs.as_slice() else {
        return Err("enclosure comparison requires four checked Value inlets".into());
    };
    Ok([
        producer_for(fragment, comparison, &left.port_id, &left_source.port_id)?,
        producer_for(fragment, comparison, &right.port_id, &right_source.port_id)?,
    ])
}

fn producer_for<'a>(
    fragment: &'a PlanFragment,
    comparison: &PlannedGear,
    operand: &PortId,
    witness: &PortId,
) -> Result<&'a PlannedGear, String> {
    let envelope = sole_input(fragment, &comparison.placement_id, operand)?;
    let original = sole_input(fragment, &comparison.placement_id, witness)?;
    let producer = fragment
        .placements
        .iter()
        .find(|placement| placement.placement_id == envelope.source_placement_id)
        .ok_or("enclosure comparison producer is missing from its fragment")?;
    let [input] = producer.inputs.as_slice() else {
        return Err("enclosure comparison producer must have one checked Value inlet".into());
    };
    let [output] = producer.outputs.as_slice() else {
        return Err("enclosure comparison producer must have one checked Value outlet".into());
    };
    if input.temporal != PortTemporal::Value
        || input.value_kind.as_str() != MATHEMATICAL_VALUE_ID
        || output.temporal != PortTemporal::Value
        || output.port_id != envelope.source_port_id
        || output.value_kind != envelope.value_kind
    {
        return Err("enclosure comparison operand Cord differs from the selected producer".into());
    }
    let source = sole_input(fragment, &producer.placement_id, &input.port_id)?;
    if original.source_placement_id != source.source_placement_id
        || original.source_port_id != source.source_port_id
        || original.value_kind != source.value_kind
        || original.value_kind.as_str() != MATHEMATICAL_VALUE_ID
    {
        return Err("enclosure comparison witness is not a fan-out of the producer input".into());
    }
    Ok(producer)
}

fn sole_input<'a>(
    fragment: &'a PlanFragment,
    sink: &PlacementId,
    port: &PortId,
) -> Result<&'a PlannedConnection, String> {
    let mut matches = fragment.connections.iter().filter(|cord| {
        &cord.sink_placement_id == sink
            && &cord.sink_port_id == port
            && cord.track == ConnectionTrack::Payload
    });
    let cord = matches
        .next()
        .ok_or("enclosure comparison input has no sealed Cord")?;
    if matches.next().is_some()
        || cord.temporal != PortTemporal::Value
        || cord.selected_line.is_some()
        || !cord.admitted_lines.is_empty()
        || fragment.fore_ports.iter().any(|fore| {
            fore.direction == PortDirection::Input
                && fore.track == ConnectionTrack::Payload
                && &fore.placement_id == sink
                && &fore.gear_port_id == port
        })
    {
        return Err("enclosure comparison needs one local Value Cord per input".into());
    }
    Ok(cord)
}
