//! Derive the checked requirements of a closed numerical producer and its direct Cords.
//! This describes authored meaning only. It does not select or admit a physical Back.
use super::*;

pub(super) fn checked(
    plot: &ExpandedCanonicalPlot,
) -> Result<Option<ClosedNumericalAlternatives>, PlannerError> {
    if plot.gears.len() < 2
        || plot.gears.len() > MAXIMUM_CONSUMERS + 1
        || plot.connections.len() != plot.gears.len() - 1
        || !plot.activations.is_empty()
        || !plot.shared_pools.is_empty()
        || !plot.realization_backs.is_empty()
    {
        return Ok(None);
    }
    let mut sources = plot
        .gears
        .iter()
        .filter(|g| g.kind_id.as_str() == "math/realize");
    let Some(source) = sources.next() else {
        return Ok(None);
    };
    if sources.next().is_some()
        || !source.inputs.is_empty()
        || source.outputs.len() != 1
        || source.outputs[0].port_id.as_str() != "result"
        || source.outputs[0].temporal != PortTemporal::Value
        || !source.pool_references.is_empty()
        || !source.resource_ports.is_empty()
        || !source.terminal_transductions.is_empty()
    {
        return Ok(None);
    }
    if plot
        .gears
        .iter()
        .filter(|g| g.gear_id != source.gear_id)
        .any(|g| {
            !marker(&g.semantic_contract)
                || g.inputs.len() != 1
                || !g.outputs.is_empty()
                || !g.pool_references.is_empty()
                || !g.resource_ports.is_empty()
        })
    {
        return Ok(None);
    }
    plot.validate_expansion()
        .map_err(|why| PlannerError::InvalidPlotIdentity(why.to_string()))?;
    let mut demands = BTreeMap::new();
    for consumer in plot.gears.iter().filter(|g| g.gear_id != source.gear_id) {
        let input = &consumer.inputs[0];
        let mut routes = plot
            .connections
            .iter()
            .filter(|c| c.sink_gear_id == consumer.gear_id);
        let Some(c) = routes.next() else {
            return Ok(None);
        };
        if routes.next().is_some()
            || c.source_gear_id != source.gear_id
            || c.source_port_id != source.outputs[0].port_id
            || c.sink_port_id != input.port_id
            || c.track != ConnectionTrack::Payload
            || c.temporal != PortTemporal::Value
            || input.temporal != PortTemporal::Value
            || c.value_kind != input.value_kind
            || c.value_kind != source.outputs[0].value_kind
        {
            return Ok(None);
        }
        let policy = declared(
            &consumer.gear_id,
            &consumer.semantic_contract,
            &consumer.configuration,
        )?
        .unwrap_or(NumericalDemandPolicy::Inherited);
        let d = producer_policy(
            &source.gear_id,
            &source.semantic_contract,
            &source.configuration,
            &[(consumer.gear_id.clone(), policy)],
        )?;
        if demands.insert(crate::connection_endpoints(c), d).is_some() {
            return Err(invalid(
                &consumer.gear_id,
                "duplicate independent numerical Cord",
            ));
        }
    }
    Ok(Some(ClosedNumericalAlternatives {
        producer: source.gear_id.clone(),
        demands,
    }))
}
