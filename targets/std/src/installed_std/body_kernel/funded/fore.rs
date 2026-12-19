//! Preparation memory for the sealed local Fore routes.
use super::*;

pub(super) fn output_items(
    port: &conduit_core::PlannedForePort,
    interaction_items: u16,
    residence: Option<crate::body_execution::BodyExecutionResidence<'_>>,
) -> u16 {
    match (residence, port.temporal) {
        (Some(selected), conduit_core::PortTemporal::Current) => selected.current_output_capacity,
        (Some(_), conduit_core::PortTemporal::Value) => 1,
        _ => port.item_capacity.max(interaction_items.max(1)),
    }
}

pub(super) fn backing(
    bytes: &mut usize,
    request: &BodyRunRequest<'_>,
    interactions: &[&BodyLiveForeQueue],
    interaction_items: u16,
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
        if let Some(queue) = interactions.iter().find(|queue| queue.port() == port) {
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
                    .resident_flow_backing_bytes()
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
        let count = usize::from(output_items(port, interaction_items, residence));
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

pub(super) fn validate_interactions(
    request: &BodyRunRequest<'_>,
    queues: &[&BodyLiveForeQueue],
) -> Result<u16, String> {
    if queues.is_empty() {
        return Ok(0);
    }
    let input_count = request
        .plan
        .plots
        .iter()
        .flat_map(|part| &part.plan.fragments)
        .flat_map(|fragment| &fragment.fore_ports)
        .filter(|port| port.direction == PortDirection::Input)
        .count();
    if input_count != queues.len() || queues.len() > conduit_body::MAX_BODY_PLOTS {
        return Err("funded interaction queues differ from the sealed Fore input extent".into());
    }
    queues
        .iter()
        .enumerate()
        .try_fold(0_u16, |total, (index, queue)| {
            let mut matching = request
                .plan
                .plots
                .iter()
                .filter(|part| queue.matches_plan(&part.plan, request.control));
            let Some(part) = matching.next() else {
                return Err("funded live Fore queue has no exact selected Plan".into());
            };
            if matching.next().is_some()
                || !supports_live_input(&part.plan.fragments[0], queue.port())
                || queue.resident_flow_backing_bytes().is_none()
                || queues[..index]
                    .iter()
                    .any(|prior| prior.port() == queue.port())
            {
                return Err(
                    "funded live inputs require distinct exact local Fores with a funded contract"
                        .into(),
                );
            }
            total
                .checked_add(queue.maximum_items())
                .ok_or_else(|| "funded interaction lifetime overflow".into())
        })
}

fn supports_live_input(
    fragment: &conduit_core::PlanFragment,
    port: &conduit_core::PlannedForePort,
) -> bool {
    if port.value_kind.as_str() == conduit_face::FACE_INTERACTION_VALUE_KIND {
        return port.gear_port_id.as_str() == "interaction"
            && port.item_capacity == 1
            && port.byte_capacity as usize == conduit_face::MAX_FACE_INTERACTION_BYTES;
    }
    let supported = match port.gear_port_id.as_str() {
        "body-reply" => {
            port.value_kind.as_str() == conduit_chat::CHAT_REPLY_SEGMENT_VALUE_KIND
                && port.byte_capacity <= conduit_chat::MAXIMUM_CHAT_REPLY_ENVELOPE_BYTES
        }
        "body-message" => {
            port.value_kind.as_str() == conduit_text::TEXT_VALUE_KIND
                && port.byte_capacity <= conduit_chat::MAXIMUM_CHAT_MESSAGE_BYTES
        }
        _ => false,
    };
    supported
        && fragment.placements.iter().any(|placement| {
            placement.placement_id == port.placement_id
                && placement.implementation_id.as_str()
                    == conduit_std_offers::NATIVE_CHAT_AUTHORED_STATE_IMPLEMENTATION
        })
}
