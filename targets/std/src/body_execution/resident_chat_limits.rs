//! Finite queue requirements for the ordinary resident Chat partition.
use conduit_core::{ConnectionTrack, PortDirection};
use conduit_planner::{ConnectionEndpoints, ConnectionQueueLimits, ForeBoundaryKey};
use conduit_plot::ExpandedAuthoringPlot;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct ResidentChatQueueLimits {
    pub connections: BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
    pub boundaries: BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
}

pub fn resident_chat_queue_limits(plot: &ExpandedAuthoringPlot) -> ResidentChatQueueLimits {
    use conduit_chat as chat;
    use conduit_tongues as speech;
    let expanded = &plot.expanded;
    if !expanded
        .gears
        .iter()
        .any(|gear| gear.kind_id.as_str() == chat::RESIDENT_CHAT_FACE_PUBLICATION_KIND)
    {
        return ResidentChatQueueLimits::default();
    }
    let queue = |byte_capacity| ConnectionQueueLimits {
        item_capacity: 1,
        byte_capacity,
    };
    let connections = expanded
        .connections
        .iter()
        .filter_map(|cord| {
            let source = expanded
                .gears
                .iter()
                .find(|gear| gear.gear_id == cord.source_gear_id)?;
            let sink = expanded
                .gears
                .iter()
                .find(|gear| gear.gear_id == cord.sink_gear_id)?;
            let bytes = conduit_planner::checked_connection_value_bytes(
                &source.checked_front(),
                &cord.source_port_id,
                &sink.checked_front(),
                &cord.sink_port_id,
                cord.track,
            )
            .or_else(|| {
                // ChatMessage is an externally supplied nominal carrier.
                (cord.value_kind.as_str() == speech::CHAT_MESSAGE_VALUE_KIND
                    && cord.track == ConnectionTrack::Payload)
                    .then_some(speech::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32)
            })?;
            Some((
                (
                    cord.source_gear_id.clone(),
                    cord.source_port_id.clone(),
                    cord.sink_gear_id.clone(),
                    cord.sink_port_id.clone(),
                ),
                queue(bytes),
            ))
        })
        .collect();
    let boundaries = plot
        .input_bindings
        .iter()
        .filter_map(|binding| {
            if binding.track != ConnectionTrack::Payload {
                return None;
            }
            let input = plot
                .front
                .inputs()
                .iter()
                .find(|port| port.port_id == binding.front_port_id)?;
            if input.value_kind.as_str() != speech::CHAT_MESSAGE_VALUE_KIND {
                return None;
            }
            Some((
                ForeBoundaryKey {
                    direction: PortDirection::Input,
                    front_port_id: binding.front_port_id.clone(),
                    track: ConnectionTrack::Payload,
                },
                queue(speech::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32),
            ))
        })
        .collect();
    ResidentChatQueueLimits {
        connections,
        boundaries,
    }
}
