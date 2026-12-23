//! Preparation memory for the sealed local Fore routes.
use super::*;

pub(super) fn output_items(
    port: &conduit_core::PlannedForePort,
    interaction: &[&BodyLiveForeQueue],
    residence: Option<crate::body_execution::BodyExecutionResidence<'_>>,
) -> u16 {
    match (residence, port.temporal) {
        (Some(selected), conduit_core::PortTemporal::Current) => selected.current_output_capacity,
        (Some(_), conduit_core::PortTemporal::Value) => 1,
        _ => port.item_capacity.max(
            interaction
                .iter()
                .map(|queue| queue.maximum_items())
                .sum::<u16>()
                .max(1),
        ),
    }
}

pub(super) fn backing(
    bytes: &mut usize,
    request: &BodyRunRequest<'_>,
    interaction: &[&BodyLiveForeQueue],
    residence: Option<crate::body_execution::BodyExecutionResidence<'_>>,
) -> Result<(), String> {
    use conduit_plan_lowering::lowering::LoweredForePort;
    let mut outputs = 0usize;
    for port in request
        .plan
        .plots
        .iter()
        .flat_map(|p| &p.plan.fragments[0].fore_ports)
    {
        let mut descriptor = port
            .front_port_id
            .0
            .len()
            .checked_add(port.value_kind.0.len())
            .ok_or("Tick Fore identity overflow")?;
        if let Some(abnormal) = &port.abnormal_kind {
            add(&mut descriptor, abnormal.0.len())?;
        }
        if let Some(contract) = &port.value_contract {
            add(&mut descriptor, contract.value_kind.0.len())?;
        }
        if let Some(queue) = interaction.iter().find(|queue| queue.port() == port) {
            add(bytes, descriptor)?;
            add(bytes, size_of::<LoweredForePort>())?;
            add(bytes, size_of::<(usize, &LoweredForePort)>())?;
            add(bytes, size_of::<&LoweredForePort>())?;
            add(
                bytes,
                size_of::<super::super::super::external_fore_feeder::LiveForeFeeder>(),
            )?;
            add(
                bytes,
                size_of::<(conduit_kernel::RemoteEndpointId, conduit_kernel::CordId)>(),
            )?;
            add(
                bytes,
                queue
                    .funded_interaction_backing_bytes()
                    .ok_or("Tick interaction backing overflow")?,
            )?;
            continue;
        }
        if port.direction == PortDirection::Input {
            add(bytes, descriptor)?;
            add(bytes, size_of::<LoweredForePort>())?;
            add(bytes, size_of::<(usize, &LoweredForePort)>())?;
            add(bytes, size_of::<&LoweredForePort>())?;
            continue;
        }
        // ports + output slot each retain an independent descriptor clone.
        add(bytes, descriptor)?;
        add(bytes, descriptor)?;
        add(bytes, size_of::<LoweredForePort>())?;
        add(bytes, size_of::<fore_route::OutputSlots>())?;
        add(bytes, size_of::<(usize, &LoweredForePort)>())?;
        let count = usize::from(output_items(port, interaction, residence));
        outputs = outputs
            .checked_add(count)
            .ok_or("Tick Fore slot overflow")?;
        add(bytes, array::<ExternalForeDelivery>(count)?)?;
        add(bytes, array::<ExternalForeDelivery>(count)?)?;
        let identity = size_of::<crate::fore_delivery::ExternalForeIdentity>()
            .checked_add(2 * size_of::<usize>())
            .and_then(|n| n.checked_add(port.front_port_id.0.len()))
            .and_then(|n| n.checked_add(port.value_kind.0.len()))
            .ok_or("Tick Fore identity overflow")?;
        // Shared identity may be counted conservatively per escaped slot.
        add(
            bytes,
            identity
                .checked_mul(count)
                .ok_or("Tick Fore identity backing overflow")?,
        )?;
        // Vec-to-Arc publication temporarily retains the source payload too.
        add(
            bytes,
            (port.byte_capacity as usize)
                .checked_mul(count)
                .ok_or("Tick Fore payload staging overflow")?,
        )?;
        add(
            bytes,
            crate::fore_delivery::payload_backing_bytes(port.byte_capacity as usize)
                .and_then(|size| size.checked_mul(count))
                .ok_or("Tick Fore payload backing overflow")?,
        )?;
    }
    let _ = outputs;
    add(
        bytes,
        array::<fore_route::AcknowledgedInput>(
            crate::installed_std::keyboard_input_completion::MAX_COMPLETED_INPUT_EVENTS
                .next_power_of_two(),
        )?,
    )?;
    Ok(())
}

pub(super) fn validate_interaction(
    request: &BodyRunRequest<'_>,
    queues: &[&BodyLiveForeQueue],
) -> Result<(), String> {
    let inputs = request
        .plan
        .plots
        .iter()
        .flat_map(|part| &part.plan.fragments)
        .flat_map(|fragment| &fragment.fore_ports)
        .filter(|port| port.direction == PortDirection::Input)
        .count();
    if inputs != queues.len()
        || queues.len() > conduit_body::MAX_BODY_PLOTS
        || queues.iter().enumerate().any(|(index, queue)| {
            let mut plans = request.plan.plots.iter().filter(|part| {
                queue.matches_plan(&part.plan, request.control)
                    && (!queue.is_resident_chat_input()
                        || queue.matches_resident_chat_plan(&part.plan))
            });
            plans.next().is_none()
                || plans.next().is_some()
                || queues[..index].iter().any(|prior| {
                    prior.port().front_port_id == queue.port().front_port_id
                        && prior.port().track == queue.port().track
                })
                || queue.funded_interaction_backing_bytes().is_none()
        })
    {
        return Err(
            "funded live inputs must match exact local interaction or resident Chat Fores".into(),
        );
    }
    Ok(())
}

/// The selected compiler has one precomputed reply per request. Keep all
/// other non-resident input shapes closed until their work is accounted for.
pub(super) fn validate_source_check(
    request: &BodyRunRequest<'_>,
    inputs: &[ExternalForeInput],
    interaction: &[&BodyLiveForeQueue],
) -> Result<(), String> {
    let refuse = || "funded Source check requires one local request and reply".to_string();
    let [plot] = request.plan.plots.as_slice() else {
        return Err(refuse());
    };
    let [fragment] = plot.plan.fragments.as_slice() else {
        return Err(refuse());
    };
    let [gear] = fragment.placements.as_slice() else {
        return Err(refuse());
    };
    let [input] = inputs else {
        return Err(refuse());
    };
    if !interaction.is_empty()
        || gear.implementation_id.as_str() != conduit_std_offers::SOURCE_CHECK_IMPLEMENTATION
        || fragment.fore_ports.len() != 2
        || !fragment.fore_ports.iter().all(|port| {
            port.placement_id == gear.placement_id
                && port.selected_line.is_none()
                && port.item_capacity == 1
                && port.track == conduit_core::ConnectionTrack::Payload
                && match port.direction {
                    PortDirection::Input => {
                        port.front_port_id == input.front_port_id
                            && port.track == input.track
                            && input.bytes.len() <= port.byte_capacity as usize
                    }
                    PortDirection::Output => true,
                }
        })
        || fragment
            .fore_ports
            .iter()
            .filter(|p| p.direction == PortDirection::Input)
            .count()
            != 1
    {
        return Err(refuse());
    }
    let port = fragment
        .fore_ports
        .iter()
        .find(|p| p.direction == PortDirection::Input)
        .ok_or_else(refuse)?;
    if !conduit_core::validate_canonical_structured_value(&input.bytes)
        .is_ok_and(|value| value.matches_profile(&port.value_kind))
    {
        return Err("Source check request differs from its contract".into());
    }
    Ok(())
}

pub(super) fn add_single_input_backing(bytes: &mut usize) -> Result<(), String> {
    use super::super::super::external_fore_feeder::PreparedForeInputs;
    let backing = PreparedForeInputs::finite_preparation_backing_bound(1, 1)
        .ok_or("Source check input backing overflow")?;
    add(bytes, backing)
}
