//! Controlled output coverage only. No transcript or model result is needed.
use super::BoundPlaybackEcho;
use conduit_core::{
    encode_count, StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
};
pub(super) const SOURCE: &str =
    include_str!("../../../../plots/live-conversation/familiarity-playback.conduit");
pub(super) const ENTRY: &str = "familiarity-playback";

pub(super) fn input(
    program: &conduit_plot::PortableExpressionProgram,
    bound: &BoundPlaybackEcho,
    accounted: bool,
) -> Vec<u8> {
    let summary = bound.summary();
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!()
    };
    let values = fields
        .iter()
        .map(|field| {
            let bytes = match field.name() {
                "playback_accounted_for" => vec![u8::from(accounted)],
                "capture_frames" => encode_count(summary.capture_frames).to_vec(),
                "playback_reference_frames" => {
                    encode_count(summary.playback_reference_frames).to_vec()
                }
                other => panic!("unexpected evidence {other}"),
            };
            let value = StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap();
            StructuredFieldValue::new(field.name(), value).unwrap()
        })
        .collect();
    StructuredInfoValue::record(program.input_type.clone(), values)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}
