//! Synthetic evidence only. The same evaluator checks admission and refusal.
use conduit_core::{
    encode_count, StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
    StructuredInfoValueShape,
};
use conduit_plot::PreparedPortableExpressionEvaluator;

const SOURCE: &str = include_str!("../../../../plots/live-conversation/familiarity-sample.conduit");

#[test]
fn confirmation_and_source_evidence_precede_storage_eligibility() {
    let program = super::program(SOURCE, "familiarity-sample");
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!()
    };
    let mut evaluator = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    let evidence = |changes: &[(&str, u64)]| {
        let mut applied = 0;
        let values = fields
            .iter()
            .map(|field| {
                let default = match field.name() {
                    "consent_revision" | "current_consent_revision" => Some(3),
                    "gallery_generation" | "current_gallery_generation" => Some(9),
                    "first_frame" | "free_first" => Some(100),
                    "end_frame" | "free_end" => Some(300),
                    "usable_frames" | "minimum_usable_frames" => Some(200),
                    "retained_samples" => Some(2),
                    "sample_capacity" => Some(3),
                    _ => None,
                };
                let value = changes
                    .iter()
                    .find(|(name, _)| *name == field.name())
                    .map_or(default.unwrap_or(1), |(_, v)| {
                        applied += 1;
                        *v
                    });
                let bytes = if default.is_some() {
                    encode_count(value).to_vec()
                } else {
                    vec![u8::try_from(value).unwrap()]
                };
                let leaf = StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap();
                StructuredFieldValue::new(field.name(), leaf).unwrap()
            })
            .collect();
        assert_eq!(applied, changes.len());
        StructuredInfoValue::record(program.input_type.clone(), values)
            .unwrap()
            .canonical_bytes()
            .unwrap()
    };
    let mut check = |changes: &[(&str, u64)], expected: &str| {
        let input = evidence(changes);
        let actual = evaluator.evaluate(&input).unwrap();
        assert_eq!(actual, program.evaluate(&input).unwrap(), "{changes:?}");
        let output = StructuredInfoValue::from_canonical_bytes(actual).unwrap();
        let StructuredInfoValueShape::Variant { tag, .. } = output.shape() else {
            panic!()
        };
        assert_eq!(tag, expected, "{changes:?}");
    };
    check(&[], "eligible");
    for (field, reason) in [
        ("local_enrollment_consent", "consent_missing"),
        ("participant_bound", "confirmation_missing"),
        ("sample_confirmed", "confirmation_missing"),
        ("session_current", "stale_evidence"),
        ("current_gallery_generation", "stale_evidence"),
        ("consent_revision", "stale_evidence"),
        ("compatible_profile", "unsupported_profile"),
        ("source_bound", "uncertain_source"),
        ("live_external_speaker", "uncertain_source"),
        ("single_speaker", "uncertain_source"),
        ("playback_clear", "uncertain_source"),
        ("quality_passed", "insufficient_quality"),
        ("minimum_usable_frames", "insufficient_speech"),
        ("history_complete", "incomplete_history"),
        ("unseen_lineage", "repeated_evidence"),
        ("sample_capacity", "capacity_exhausted"),
    ] {
        check(&[(field, 0)], reason);
    }
    check(&[("first_frame", 301)], "invalid_extent");
    check(&[("end_frame", 100)], "invalid_extent");
    check(&[("usable_frames", 201)], "invalid_extent");
    check(&[("usable_frames", 199)], "insufficient_speech");
    check(&[("free_first", 101)], "repeated_evidence");
    check(&[("free_end", 299)], "repeated_evidence");
    check(
        &[("free_first", 300), ("free_end", 100)],
        "repeated_evidence",
    );
    check(&[("retained_samples", 3)], "capacity_exhausted");
    check(
        &[("current_consent_revision", 4), ("unseen_lineage", 0)],
        "stale_evidence",
    );
    check(
        &[("local_enrollment_consent", 0), ("sample_capacity", 0)],
        "consent_missing",
    );
    check(
        &[
            ("first_frame", u64::MAX - 200),
            ("end_frame", u64::MAX),
            ("free_end", u64::MAX),
        ],
        "eligible",
    );

    // A source-only change to the minimum boundary must affect both paths.
    let strict = super::program(
        &SOURCE.replace(
            ".usable_frames < .minimum_usable_frames",
            ".usable_frames <= .minimum_usable_frames",
        ),
        "familiarity-sample",
    );
    let mut prepared = PreparedPortableExpressionEvaluator::new(&strict).unwrap();
    let boundary = evidence(&[]);
    let actual = prepared.evaluate(&boundary).unwrap();
    assert_eq!(actual, strict.evaluate(&boundary).unwrap());
    assert!(matches!(
        StructuredInfoValue::from_canonical_bytes(actual)
            .unwrap()
            .shape(),
        StructuredInfoValueShape::Variant {
            tag: "insufficient_speech",
            ..
        }
    ));
    let above = evidence(&[("minimum_usable_frames", 199)]);
    assert_eq!(
        prepared.evaluate(&above).unwrap(),
        program.evaluate(&above).unwrap()
    );
}
