//! Finite queue requirements for the ordinary resident Chat partition.
use conduit_core::{port_id, ConnectionTrack, PortDirection};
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
            let bytes = match (source.kind_id.as_str(), cord.source_port_id.as_str()) {
                (chat::BODY_CONVERSATION_CONTEXT_KIND, "context") => {
                    chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES as u32
                }
                (chat::BODY_CHAT_TURN_PROMPT_KIND, "human-message") => {
                    speech::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32
                }
                (chat::BODY_CHAT_TURN_PROMPT_KIND, "request") => {
                    chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES as u32
                }
                (conduit_ai::LLM_STREAM_GENERATE_TURNS_KIND, "result") => {
                    conduit_ai::MAXIMUM_GENERATED_TURN_EVENT_BYTES as u32
                }
                (speech::SPEECH_COMMIT_TURNS_KIND, "segments") => {
                    speech::MAXIMUM_COMMITTED_TURN_SPEECH_BYTES as u32
                }
                (chat::COMMITTED_CHAT_TURNS_FACE_KIND, "face") => {
                    chat::MAXIMUM_COMMITTED_CHAT_FACE_BYTES
                }
                _ => return None,
            };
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
            if binding.track != ConnectionTrack::Payload
                || binding.gear_port_id.as_str() != "message"
                || !expanded.gears.iter().any(|gear| {
                    gear.gear_id == binding.gear_id
                        && gear.kind_id.as_str() == chat::BODY_CHAT_TURN_PROMPT_KIND
                })
            {
                return None;
            }
            Some((
                ForeBoundaryKey {
                    direction: PortDirection::Input,
                    front_port_id: port_id(binding.front_port_id.as_str()),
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
