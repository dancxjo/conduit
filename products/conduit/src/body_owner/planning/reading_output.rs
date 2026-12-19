//! Plan the ordinary spoken Mask output against its explicitly selected speaker.
use conduit_core::{ConnectionTrack, PortDirection, PortTemporal};
use conduit_planner::{ConnectionEndpoints, ConnectionQueueLimits, ForeBoundaryKey};
use conduit_plot::ExpandedAuthoringPlot;
use conduit_std_host::StdHost;
use std::collections::BTreeMap;

pub(crate) struct ReadingOutputEvidence {
    pub(crate) grants: [conduit_core::AuthorityGrant; 2],
    pub(crate) realization: conduit_core::RealizationAdvertisement,
    pub(crate) resource: conduit_core::ResourceObservation,
}

pub(crate) fn admit(
    plot: &ExpandedAuthoringPlot,
    host: &StdHost,
    cords: &mut BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
    boundaries: &mut BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
) -> Result<Option<ReadingOutputEvidence>, String> {
    if !admit_queues(plot, cords, boundaries)? {
        return Ok(None);
    }
    let (speaker_grant, realization, resource) = host.selected_observed_speaker_for_reading()?;
    Ok(Some(ReadingOutputEvidence {
        grants: [
            host.reply_streaming_speech_authority_grant()?,
            speaker_grant,
        ],
        realization,
        resource,
    }))
}

pub(crate) fn admit_queues(
    plot: &ExpandedAuthoringPlot,
    cords: &mut BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
    boundaries: &mut BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
) -> Result<bool, String> {
    let ([input], [output], [front_input], [front_output]) = (
        plot.input_bindings.as_slice(),
        plot.output_bindings.as_slice(),
        plot.front.inputs(),
        plot.front.outputs(),
    ) else {
        return Ok(false);
    };
    let front_matches = |port: &conduit_core::PortDescriptor, kind: &str| {
        port.value_kind.as_str() == kind && port.temporal == (PortTemporal::Flow { closes: true })
    };
    if !front_matches(
        front_input,
        conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND,
    ) || !front_matches(
        front_output,
        conduit_std_host::spoken_face_mask::REPLY_PLAYBACK_COMPLETION_VALUE_KIND,
    ) {
        return Ok(false);
    }
    let find = |kind: &str| {
        let mut gears = plot
            .expanded
            .gears
            .iter()
            .filter(|gear| gear.kind_id.as_str() == kind);
        let gear = gears.next()?;
        gears.next().is_none().then_some(&gear.gear_id)
    };
    let voice = find(conduit_tongues::SPEECH_SYNTHESIZE_REPLY_EVENTS_KIND)
        .ok_or("reading output has no exact reply synthesis Gear")?;
    let convert = find(conduit_semantic_catalog::AUDIO_CONVERT_PCM_REPLY_KIND)
        .ok_or("reading output has no exact reply PCM converter")?;
    let speaker = find(conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_PLAY_KIND)
        .ok_or("reading output has no exact observed speaker Gear")?;
    let speech_kind = conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND;
    let receipt_kind = conduit_std_host::spoken_face_mask::REPLY_PLAYBACK_COMPLETION_VALUE_KIND;
    let pcm_kind = conduit_std_host::spoken_face_mask::PCM_REPLY_EVENT_VALUE_KIND;
    let speech_bytes = conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32;
    let receipt_bytes = conduit_std_host::spoken_face_mask::REPLY_PLAYBACK_COMPLETION_BYTES as u32;
    let mut route = vec![
        (
            voice,
            "audio",
            convert,
            "audio",
            pcm_kind,
            conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES,
        ),
        (
            convert,
            "converted",
            speaker,
            "audio",
            pcm_kind,
            conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES,
        ),
    ];
    let (first, first_port, last, last_port, gear_count) = match (
        find(conduit_std_offers::SPOKEN_SEGMENT_FORWARD_KIND),
        find(conduit_std_offers::PLAYBACK_RECEIPT_FORWARD_KIND),
    ) {
        (Some(send), Some(receive)) => {
            route.extend([
                (send, "output", voice, "text", speech_kind, speech_bytes),
                (
                    speaker,
                    "completion",
                    receive,
                    "input",
                    receipt_kind,
                    receipt_bytes,
                ),
            ]);
            (send, "input", receive, "output", 5)
        }
        (None, None) => (voice, "text", speaker, "completion", 3),
        _ => return Err("reading output needs both typed forwarding Gears".into()),
    };
    if plot.expanded.gears.len() != gear_count
        || plot.expanded.connections.len() != route.len()
        || &input.gear_id != first
        || input.gear_port_id.as_str() != first_port
        || input.track != ConnectionTrack::Payload
        || &output.gear_id != last
        || output.gear_port_id.as_str() != last_port
        || output.track != ConnectionTrack::Payload
    {
        return Err("reading output does not match its ordinary spoken route".into());
    }
    for (source, port, sink, sink_port, kind, byte_capacity) in route {
        let connection = plot
            .expanded
            .connections
            .iter()
            .find(|cord| {
                &cord.source_gear_id == source
                    && cord.source_port_id.as_str() == port
                    && &cord.sink_gear_id == sink
                    && cord.sink_port_id.as_str() == sink_port
                    && cord.track == ConnectionTrack::Payload
                    && cord.value_kind.as_str() == kind
            })
            .ok_or("reading output lacks an exact typed route Cord")?;
        cords.insert(
            (
                connection.source_gear_id.clone(),
                connection.source_port_id.clone(),
                connection.sink_gear_id.clone(),
                connection.sink_port_id.clone(),
            ),
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        );
    }
    for (direction, binding, byte_capacity) in [
        (
            PortDirection::Input,
            input,
            conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
        ),
        (
            PortDirection::Output,
            output,
            conduit_std_host::spoken_face_mask::REPLY_PLAYBACK_COMPLETION_BYTES as u32,
        ),
    ] {
        boundaries.insert(
            ForeBoundaryKey {
                direction,
                front_port_id: binding.front_port_id.clone(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        );
    }
    Ok(true)
}
