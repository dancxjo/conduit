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
    let ([input], [output], [front_input], [front_output]) = (
        plot.input_bindings.as_slice(),
        plot.output_bindings.as_slice(),
        plot.front.inputs(),
        plot.front.outputs(),
    ) else {
        return Ok(None);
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
        return Ok(None);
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
    if plot.expanded.gears.len() != 3
        || plot.expanded.connections.len() != 2
        || &input.gear_id != voice
        || input.gear_port_id.as_str() != "text"
        || input.track != ConnectionTrack::Payload
        || &output.gear_id != speaker
        || output.gear_port_id.as_str() != "completion"
        || output.track != ConnectionTrack::Payload
    {
        return Err(
            "reading output does not match its ordinary voice, converter and speaker".into(),
        );
    }
    for (source, port, sink, byte_capacity) in [
        (
            voice,
            "audio",
            convert,
            conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES,
        ),
        (
            convert,
            "converted",
            speaker,
            conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES,
        ),
    ] {
        let connection = plot
            .expanded
            .connections
            .iter()
            .find(|cord| {
                &cord.source_gear_id == source
                    && cord.source_port_id.as_str() == port
                    && &cord.sink_gear_id == sink
                    && cord.sink_port_id.as_str() == "audio"
                    && cord.track == ConnectionTrack::Payload
                    && cord.value_kind.as_str()
                        == conduit_std_host::spoken_face_mask::PCM_REPLY_EVENT_VALUE_KIND
            })
            .ok_or("reading output lacks its exact ordered PCM Cord")?;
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
