//! Bound the media, recognition and committed-turn stages of a standing input.
use conduit_core::{ConnectionTrack, PortDirection};
use conduit_planner::{ConnectionEndpoints, ConnectionQueueLimits, ForeBoundaryKey};
use conduit_plot::ExpandedAuthoringPlot;
use std::collections::BTreeMap;

pub(super) fn admit(
    plot: &ExpandedAuthoringPlot,
    cords: &mut BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
    boundaries: &mut BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
) -> Result<(), String> {
    let find = |kind| {
        let mut gears = plot
            .expanded
            .gears
            .iter()
            .filter(|gear| gear.kind_id.as_str() == kind);
        let first = gears.next()?;
        gears.next().is_none().then_some(&first.gear_id)
    };
    let Some(capture) = find(conduit_semantic_catalog::STOPPABLE_MICROPHONE_PCM_SOURCE_KIND) else {
        return Ok(());
    };
    let [output] = plot.output_bindings.as_slice() else {
        return Ok(());
    };
    let Some(commit) = find(conduit_tongues::COMMIT_RECOGNIZED_TURN_KIND) else {
        return Ok(());
    };
    if &output.gear_id != commit
        || output.gear_port_id.as_str() != "message"
        || output.track != ConnectionTrack::Payload
    {
        return Ok(());
    }
    let endpoint = find(conduit_tongues::SPEECH_ENDPOINT_TO_CLIPS_KIND)
        .ok_or("standing recognition has no exact utterance endpoint")?;
    let recognize = find(conduit_tongues::SPEECH_RECOGNIZE_CLIPS_KIND)
        .ok_or("standing recognition has no exact recognizer")?;
    let events = find(conduit_tongues::SPEECH_RESULTS_TO_EVENTS_KIND)
        .ok_or("standing recognition has no exact event projection")?;
    for (from, from_port, to, to_port, bytes) in [
        (
            capture,
            "pcm",
            endpoint,
            "frames",
            conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
        ),
        (
            endpoint,
            "clips",
            recognize,
            "clips",
            conduit_std_offers::SPEECH_ENDPOINT_MAXIMUM_CLIP_BYTES,
        ),
        (
            recognize,
            "results",
            events,
            "result",
            conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
        ),
        (
            events,
            "events",
            commit,
            "events",
            conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
        ),
    ] {
        let cord = plot
            .expanded
            .connections
            .iter()
            .find(|cord| {
                &cord.source_gear_id == from
                    && cord.source_port_id.as_str() == from_port
                    && &cord.sink_gear_id == to
                    && cord.sink_port_id.as_str() == to_port
                    && cord.track == ConnectionTrack::Payload
            })
            .ok_or("standing recognition lacks an exact stage Cord")?;
        cords
            .entry((
                cord.source_gear_id.clone(),
                cord.source_port_id.clone(),
                cord.sink_gear_id.clone(),
                cord.sink_port_id.clone(),
            ))
            .or_insert(ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: bytes,
            });
    }
    boundaries
        .entry(ForeBoundaryKey {
            direction: PortDirection::Output,
            front_port_id: output.front_port_id.clone(),
            track: ConnectionTrack::Payload,
        })
        .or_insert(ConnectionQueueLimits {
            item_capacity: 1,
            byte_capacity: conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32,
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standing_recognition_admits_frames_across_the_line_and_clips_locally() {
        let source = crate::plot_source::parse(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../plots/live-transcript/utterances.conduit"
        )))
        .unwrap();
        let plot = source
            .expand_named_for_authoring("standing-microphone-committed-speech-input")
            .unwrap();
        let mut cords = BTreeMap::new();
        let mut boundaries = BTreeMap::new();
        admit(&plot, &mut cords, &mut boundaries).unwrap();

        assert_eq!(cords.len(), 4);
        let bytes = |source_port: &str, sink_port: &str| {
            cords
                .iter()
                .find(|((_, from, _, to), _)| {
                    from.as_str() == source_port && to.as_str() == sink_port
                })
                .unwrap()
                .1
                .byte_capacity
        };
        assert_eq!(bytes("pcm", "frames"), 1309);
        assert_eq!(
            bytes("clips", "clips"),
            conduit_std_offers::SPEECH_ENDPOINT_MAXIMUM_CLIP_BYTES
        );
        assert_eq!(
            bytes("results", "result"),
            conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32
        );
        assert_eq!(boundaries.len(), 1);
        assert_eq!(
            boundaries.values().next().unwrap().byte_capacity,
            conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32
        );
    }
}
