//! Synthetic conformance only. Carry the authored accumulator unchanged.
//! The caller supplies the checked programs, calibrated fixture scores and
//! the expected generation independently of the hits.
use conduit_core::{
    decode_count, encode_count, StructuredFieldValue, StructuredInfoType, StructuredInfoTypeShape,
    StructuredInfoValue, StructuredInfoValueShape,
};
use conduit_plot::{PortableExpressionProgram, PreparedPortableExpressionEvaluator};
fn record(
    ty: &StructuredInfoType,
    mut value: impl FnMut(&str, &StructuredInfoType) -> StructuredInfoValue,
) -> StructuredInfoValue {
    let StructuredInfoTypeShape::Record { fields, .. } = ty.shape() else {
        panic!()
    };
    StructuredInfoValue::record(
        ty.clone(),
        fields
            .iter()
            .map(|field| {
                StructuredFieldValue::new(field.name(), value(field.name(), field.value_type()))
                    .unwrap()
            })
            .collect(),
    )
    .unwrap()
}
fn count(ty: &StructuredInfoType, n: u64) -> StructuredInfoValue {
    StructuredInfoValue::leaf(ty.clone(), encode_count(n).to_vec()).unwrap()
}
pub fn read(state: &StructuredInfoValue, key: &str) -> u64 {
    let StructuredInfoValueShape::Record(fields) = state.shape() else {
        panic!()
    };
    let StructuredInfoValueShape::Leaf(bytes) = fields
        .iter()
        .find(|f| f.name() == key)
        .unwrap()
        .value()
        .shape()
    else {
        panic!()
    };
    match bytes {
        [v] => u64::from(*v),
        _ => decode_count(bytes).unwrap(),
    }
}
pub type RankedSample = (u64, u64, u64, u64);
pub fn ranker(
    program: PortableExpressionProgram,
    gallery: u64,
    required_support: u64,
) -> impl FnMut(u64, &[RankedSample]) -> StructuredInfoValue {
    let mut evaluator = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    move |expected: u64, hits: &[RankedSample]| {
        let mut state = record(&program.output_type, |name, ty| match name {
            "generation" => count(ty, gallery),
            "required_support" => count(ty, required_support),
            "expected" => count(ty, expected),
            "valid" | "support_met" | "competitor_seen" | "comparison_complete" => {
                StructuredInfoValue::leaf(ty.clone(), vec![u8::from(name == "valid")]).unwrap()
            }
            _ => count(ty, 0),
        });
        for &(rank, generation, slot, score) in hits {
            let input = record(&program.input_type, |name, ty| match name {
                "prior" => state.clone(),
                "rank" => count(ty, rank),
                "result_generation" => count(ty, generation),
                "profile_slot" => count(ty, slot),
                "sample_score" => count(ty, score),
                _ => panic!(),
            })
            .canonical_bytes()
            .unwrap();
            let bytes = evaluator.evaluate(&input).unwrap();
            assert_eq!(bytes, program.evaluate(&input).unwrap());
            state = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
        }
        state
    }
}
pub fn display(program: PortableExpressionProgram) -> impl FnMut(&[(&str, u64)]) -> bool {
    let mut evaluator = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    move |changes| {
        let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
            panic!("expected evidence record")
        };
        let mut applied = 0;
        let values = fields
            .iter()
            .map(|field| {
                let default = match field.name() {
                    "result_generation" | "gallery_generation" => 7,
                    "score" | "minimum_score" => 80,
                    "separation" | "minimum_separation" => 9,
                    "private_view"
                    | "current_manifest"
                    | "consent_current"
                    | "confirmed_binding"
                    | "same_utterance"
                    | "single_external_speaker"
                    | "quality_passed"
                    | "compatible_calibration"
                    | "comparison_complete"
                    | "support_met"
                    | "result_consent_revision"
                    | "current_consent_revision"
                    | "winner_slot"
                    | "binding_slot"
                    | "binding_revision"
                    | "current_binding_revision" => 1,
                    field => panic!("missing synthetic fixture evidence for {field}"),
                };
                let value = changes.iter().find(|(key, _)| *key == field.name()).map_or(
                    default,
                    |(_, v)| {
                        applied += 1;
                        *v
                    },
                );
                let bytes = if field.value_type() == &program.output_type {
                    vec![u8::try_from(value).unwrap()]
                } else {
                    encode_count(value).to_vec()
                };
                let leaf = StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap();
                StructuredFieldValue::new(field.name(), leaf).unwrap()
            })
            .collect();
        assert_eq!(applied, changes.len(), "unapplied or duplicate evidence");
        let bytes = StructuredInfoValue::record(program.input_type.clone(), values)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        evaluator.evaluate(&bytes).unwrap() == [1]
    }
}
