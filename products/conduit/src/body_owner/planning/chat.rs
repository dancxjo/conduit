//! Finite Fore and Cord admission for the installed owner's native Chat route.
use conduit_core::{CapabilityOffer, ConnectionTrack, GearId, HostAdvertisement, PortDirection};
use conduit_planner::{
    ConnectionEndpoints, ConnectionQueueLimits, ForeBoundaryKey, PlacementChoices,
};
use std::collections::BTreeMap;

pub(crate) fn admit(
    plot: &conduit_plot::ExpandedAuthoringPlot,
    selected: &PlacementChoices,
    hosts: &[HostAdvertisement],
    cords: &mut BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
    boundaries: &mut BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
) -> Result<(), String> {
    let [output] = plot.output_bindings.as_slice() else {
        return Ok(());
    };
    let mut inputs = plot
        .input_bindings
        .iter()
        .filter(|input| input.gear_port_id.as_str() == "interaction");
    let (Some(input), None) = (inputs.next(), inputs.next()) else {
        return Ok(());
    };
    if input.track != ConnectionTrack::Payload
        || output.track != ConnectionTrack::Payload
        || input.gear_port_id.as_str() != "interaction"
        || output.gear_port_id.as_str() != "face"
    {
        return Ok(());
    }
    let offer = |gear: &GearId| -> Result<&CapabilityOffer, String> {
        let placement = selected
            .by_gear
            .get(gear)
            .ok_or("resident Chat has an unplaced Gear")?;
        hosts
            .iter()
            .find(|host| placement.host_id == host.host_id)
            .and_then(|host| {
                host.capabilities
                    .iter()
                    .find(|offer| placement.capability_id == offer.capability_id)
            })
            .ok_or_else(|| "resident Chat Gear has no exact selected Back".into())
    };
    if offer(&input.gear_id)?
        .implementation
        .implementation_id
        .as_str()
        != conduit_std_offers::NATIVE_CHAT_SUBMIT_IMPLEMENTATION
        || !matches!(
            offer(&output.gear_id)?
                .implementation
                .implementation_id
                .as_str(),
            conduit_std_offers::NATIVE_CHAT_STATE_IMPLEMENTATION
                | conduit_std_offers::NATIVE_CHAT_AUTHORED_STATE_IMPLEMENTATION
        )
    {
        return Ok(());
    }
    for cord in &plot.expanded.connections {
        let source = offer(&cord.source_gear_id)?;
        let sink = offer(&cord.sink_gear_id)?;
        let mut byte_capacity = source
            .limits
            .max_queue_bytes
            .min(sink.limits.max_queue_bytes);
        if cord.track == ConnectionTrack::Payload
            && cord.value_kind.as_str() == conduit_core::BOOL_INFO_ID
        {
            byte_capacity = byte_capacity.min(conduit_core::BOOL_ENCODED_LEN as u32);
        }
        cords
            .entry((
                cord.source_gear_id.clone(),
                cord.source_port_id.clone(),
                cord.sink_gear_id.clone(),
                cord.sink_port_id.clone(),
            ))
            .or_insert(ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            });
    }
    let mut boundary_specs = vec![
        (
            PortDirection::Input,
            &input.front_port_id,
            conduit_face::MAX_FACE_INTERACTION_BYTES,
        ),
        (
            PortDirection::Output,
            &output.front_port_id,
            conduit_face::MAX_FACE_TOTAL_BYTES,
        ),
    ];
    for spoken in plot
        .input_bindings
        .iter()
        .filter(|binding| binding.front_port_id != input.front_port_id)
    {
        if spoken.track != ConnectionTrack::Payload
            || spoken.gear_port_id.as_str() != "message"
            || offer(&spoken.gear_id)?.kind_id.as_str()
                != conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND
        {
            return Err("resident Chat has an unrecognized additional input Fore".into());
        }
        boundary_specs.push((
            PortDirection::Input,
            &spoken.front_port_id,
            conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES,
        ));
    }
    for (direction, port, bytes) in boundary_specs {
        boundaries.insert(
            ForeBoundaryKey {
                direction,
                front_port_id: port.clone(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: bytes as u32,
            },
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "chat/tests.rs"]
mod tests;
