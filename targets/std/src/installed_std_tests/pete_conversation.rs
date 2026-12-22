//! The authored conversation uses portable, bounded console-independent routes.
use crate::pete_conversation::PeteConversation;
use conduit_core::PortTemporal;

#[test]
fn pete_conversation_expands_with_capture_recognition_cognition_and_speech() {
    let conversation = PeteConversation::check().unwrap();
    let expanded = conversation.expanded();
    assert_eq!(
        expanded.completion,
        conduit_plot::PlotCompletionPolicy::Live
    );

    let gear = |name: &str| {
        expanded
            .gears
            .iter()
            .find(|gear| gear.gear_id.as_str().rsplit('/').next() == Some(name))
            .unwrap_or_else(|| panic!("missing Pete conversation gear {name}"))
    };
    let capture = gear("capture");
    assert_eq!(
        capture.kind_id.as_str(),
        conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND
    );
    assert_eq!(
        capture.outputs[0].temporal,
        PortTemporal::Flow { closes: true }
    );
    assert!(capture.configuration.is_empty());

    for (from, to) in [
        ("capture", "endpoint"),
        ("endpoint", "recognize"),
        ("recognize", "recognized"),
        ("recognized", "speech-text"),
        ("speech-text", "prompt"),
        ("context", "prompt"),
        ("prompt", "model"),
        ("model", "commit"),
        ("commit", "voice"),
        ("voice", "convert"),
        ("convert", "speaker"),
    ] {
        assert!(
            expanded.connections.iter().any(|connection| {
                connection.source_gear_id == gear(from).gear_id
                    && connection.sink_gear_id == gear(to).gear_id
            }),
            "missing Pete conversation Cord from {from} to {to}"
        );
    }
}
