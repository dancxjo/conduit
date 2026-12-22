//! Controlled output coverage only. No transcript or model result is needed.
use super::BoundPlaybackEcho;
use conduit_core::{
    encode_count, StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
};
#[path = "gallery_expression.rs"]
mod checked;

pub(super) fn prepare() -> impl FnMut(&BoundPlaybackEcho, bool) -> bool {
    let program = checked::expression(
        include_str!("../../../../plots/live-conversation/familiarity-playback.conduit"),
        "familiarity-playback",
    );
    let mut evaluator = conduit_plot::PreparedPortableExpressionEvaluator::new(&program).unwrap();
    move |bound, accounted| {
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
        let input = StructuredInfoValue::record(program.input_type.clone(), values)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        let decision = evaluator.evaluate(&input).unwrap();
        assert_eq!(decision, program.evaluate(&input).unwrap());
        decision == [1]
    }
}
