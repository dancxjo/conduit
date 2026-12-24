//! Recognize v5 computation definitions without granting unsupported consumption.
//! Retain exact v4 authored Types and replay their existing shared CPE unchanged.
use conduit_core::{projection::*, *};
use conduit_plot::*;
use conduit_semantic_catalog::*;
fn work() -> ExactNumericWork {
    ExactNumericWork::new(2_000_000_000)
}
fn field(ty: &StructuredInfoType, name: &str) -> StructuredInfoType {
    let StructuredInfoTypeShape::Record { fields, .. } = ty.shape() else {
        panic!()
    };
    fields
        .iter()
        .find(|f| f.name() == name)
        .unwrap()
        .value_type()
        .clone()
}
fn case(ty: &StructuredInfoType, name: &str) -> StructuredInfoType {
    let StructuredInfoTypeShape::Variant { cases, .. } = ty.shape() else {
        panic!()
    };
    cases
        .iter()
        .find(|c| c.tag() == name)
        .unwrap()
        .payload_type()
        .clone()
}
fn historical() -> StructuredInfoType {
    let source = include_str!("fixtures/numerical-types-near-v4.conduit");
    let checked =
        check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new()).unwrap();
    checked
        .native_types
        .into_iter()
        .find(|t| t.name == "NearQuantity")
        .unwrap()
        .value_type
}
fn leaf(ty: StructuredInfoType, bytes: Vec<u8>) -> StructuredInfoValue {
    StructuredInfoValue::leaf(ty, bytes).unwrap()
}
fn number(ty: StructuredInfoType, q: ExactRational) -> StructuredInfoValue {
    let mut bytes = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let n = MathematicalValue::rational(q).encode(&mut bytes).unwrap();
    bytes.truncate(n);
    leaf(ty, bytes)
}
fn record(ty: StructuredInfoType, fields: Vec<(&str, StructuredInfoValue)>) -> StructuredInfoValue {
    StructuredInfoValue::record(
        ty,
        fields
            .into_iter()
            .map(|(k, v)| StructuredFieldValue::new(k, v).unwrap())
            .collect(),
    )
    .unwrap()
}
fn tag(ty: StructuredInfoType, name: &str) -> StructuredInfoValue {
    let payload = case(&ty, name);
    StructuredInfoValue::variant(ty, name, leaf(payload, vec![])).unwrap()
}
fn exact_frame(ty: StructuredInfoType, computed: bool) -> Vec<u8> {
    let wire = Quantity::parse_plot_literal("0.1Hz").unwrap().encode();
    let requested = Quantity::parse_plot_literal("0.2Hz").unwrap();
    let source =
        RationalQuantity::from_quantity(Quantity::decode(&wire).unwrap(), &mut work()).unwrap();
    let limit = RationalQuantity::from_quantity(requested, &mut work()).unwrap();
    let domain = ExactNearProjectionDomain;
    let policy = ExactNearProjectionPolicy {
        maximum_error: limit,
    };
    let ids = NearProjectionContentIds::new(&wire, source, requested, None);
    let facts = domain.facts();
    let report = ProjectionReport::new(
        &domain,
        &policy,
        ids.input(&domain, &source, &source, &facts),
    )
    .unwrap();
    let mut evidence = vec![0; RATIONAL_NEAR_PROJECTION_EVIDENCE_MAX_BYTES];
    let n = encode_projection_evidence(
        &report,
        &ExactNearEvidenceCodec::new(policy),
        RATIONAL_NEAR_PROJECTION_EVIDENCE_LIMITS,
        &mut evidence,
    )
    .unwrap();
    evidence.truncate(n);
    let rep = field(&ty, "representation");
    let representation = if computed {
        let p = case(&rep, "binary64_computation");
        let value = record(
            p.clone(),
            vec![
                (
                    "target",
                    leaf(field(&p, "target"), IeeeF64::from_bits(0).encode().to_vec()),
                ),
                ("rounding", tag(field(&p, "rounding"), "nearest_ties_even")),
                ("program", leaf(field(&p, "program"), vec![])),
                ("incoming", leaf(field(&p, "incoming"), vec![])),
            ],
        );
        StructuredInfoValue::variant(rep, "binary64_computation", value).unwrap()
    } else {
        let p = case(&rep, "exact_rational");
        StructuredInfoValue::variant(rep, "exact_rational", number(p, source.coordinate())).unwrap()
    };
    let mut fields = vec![
        ("source", number(field(&ty, "source"), source.coordinate())),
        (
            "source-wire",
            leaf(field(&ty, "source-wire"), wire.to_vec()),
        ),
        (
            "unit",
            leaf(field(&ty, "unit"), source.unit().encode().to_vec()),
        ),
        ("role", tag(field(&ty, "role"), "linear")),
        (
            "requested-limit",
            leaf(field(&ty, "requested-limit"), requested.encode().to_vec()),
        ),
        ("limit", number(field(&ty, "limit"), limit.coordinate())),
        (
            "maximum-error",
            number(field(&ty, "maximum-error"), ExactRational::ZERO),
        ),
        ("claim", tag(field(&ty, "claim"), "exact_distance")),
        ("representation", representation),
    ];
    if ty != near_quantity_type() {
        fields.push((
            "projection-evidence",
            leaf(field(&ty, "projection-evidence"), evidence),
        ));
    }
    record(ty, fields).canonical_bytes().unwrap()
}
#[test]
fn v4_and_v5_exact_records_replay_without_retagging_their_pinned_schema() {
    let old = historical();
    let current = qualified_near_quantity_type();
    assert_ne!(old, current);
    assert_eq!(QUALIFIED_NEAR_REVISION, "numeric/quantity-near@5");
    let limit = RationalQuantity::from_quantity(
        Quantity::parse_plot_literal("0.2Hz").unwrap(),
        &mut work(),
    )
    .unwrap();
    for schema in [&old, &current] {
        let bytes = exact_frame(schema.clone(), false);
        let verifier = PreparedReportedNearVerifier::new(schema).unwrap();
        let result = verifier
            .verify(&bytes, FREQUENCY_INFO_ID, limit, None, &mut work())
            .unwrap();
        assert_eq!(
            result.representation(),
            VerifiedNearRepresentation::ExactRational
        );
        assert_eq!(
            result.source().coordinate(),
            ExactRational::ratio(1, 10, &mut work()).unwrap()
        );
        let other = if schema == &old { &current } else { &old };
        assert_eq!(
            PreparedReportedNearVerifier::new(other).unwrap().verify(
                &bytes,
                FREQUENCY_INFO_ID,
                limit,
                None,
                &mut work()
            ),
            Err(NearQuantityEvidenceRefusal::Schema)
        );
    }
}
#[test]
fn a_recognized_computation_schema_is_not_a_numerical_witness() {
    let schema = qualified_near_quantity_type();
    let bytes = exact_frame(schema.clone(), true);
    let limit = RationalQuantity::from_quantity(
        Quantity::parse_plot_literal("0.2Hz").unwrap(),
        &mut work(),
    )
    .unwrap();
    assert_eq!(
        PreparedReportedNearVerifier::new(&schema).unwrap().verify(
            &bytes,
            FREQUENCY_INFO_ID,
            limit,
            None,
            &mut work()
        ),
        Err(NearQuantityEvidenceRefusal::UnsupportedRepresentation)
    );
}

#[test]
fn computation_definitions_require_binary64_and_both_retained_artifacts() {
    for altered in [
        QUALIFIED_NEAR_SOURCE.replace(
            "target: F64 finite\n        rounding: NumericalRounding\n        program:",
            "target: F32 finite\n        rounding: NumericalRounding\n        program:",
        ),
        QUALIFIED_NEAR_SOURCE.replace("        incoming: Bytes <= 131072B\n", ""),
        QUALIFIED_NEAR_SOURCE.replace("program: Bytes <= 131072B", "program: F64 finite"),
        QUALIFIED_NEAR_SOURCE.replace(
            "projection-evidence: Bytes <= 131072B",
            "projection-evidence: Unit",
        ),
    ] {
        assert_ne!(altered, QUALIFIED_NEAR_SOURCE);
        let checked =
            check_syntax_document(&parse_syntax_document(&altered), &StartupCatalog::new())
                .unwrap();
        let malformed = checked
            .native_types
            .into_iter()
            .find(|t| t.name == "NearQuantity")
            .unwrap()
            .value_type;
        assert!(matches!(
            PreparedReportedNearVerifier::new(&malformed),
            Err(NearQuantityEvidenceRefusal::Schema)
        ));
    }
}

#[test]
fn installed_v1_stays_separate_from_reported_records() {
    let ty = near_quantity_type();
    assert_eq!(NUMERICAL_NEAR_REVISION, "numeric/quantity-near@1");
    let bytes = exact_frame(ty.clone(), false);
    let limit = RationalQuantity::from_quantity(
        Quantity::parse_plot_literal("0.2Hz").unwrap(),
        &mut work(),
    )
    .unwrap();
    let installed = PreparedNearQuantityVerifier::new(&ty).unwrap();
    installed
        .verify(&bytes, FREQUENCY_INFO_ID, limit, None, &mut work())
        .unwrap();
    assert!(matches!(
        PreparedReportedNearVerifier::new(&ty),
        Err(NearQuantityEvidenceRefusal::Schema)
    ));
    for schema in [historical(), qualified_near_quantity_type()] {
        assert!(matches!(
            PreparedNearQuantityVerifier::new(&schema),
            Err(NearQuantityEvidenceRefusal::Schema)
        ));
        let reported = PreparedReportedNearVerifier::new(&schema).unwrap();
        assert_eq!(
            reported.verify(&bytes, FREQUENCY_INFO_ID, limit, None, &mut work()),
            Err(NearQuantityEvidenceRefusal::Schema)
        );
        let mut altered = exact_frame(schema, false);
        let needle = b"numeric/";
        let offset = altered
            .windows(needle.len())
            .rposition(|b| b == needle)
            .unwrap();
        altered[offset] ^= 1;
        assert!(matches!(
            reported.verify(&altered, FREQUENCY_INFO_ID, limit, None, &mut work()),
            Err(NearQuantityEvidenceRefusal::ProjectionEvidence(_))
        ));
    }
}

#[test]
fn checking_computation_outputs_does_not_grant_an_ordinary_consumer() {
    let contract = |ty: &StructuredInfoType, max: usize| {
        CheckedValueContract::new(
            ty.profile().unwrap().value_kind().clone(),
            max as u32,
            vec![ValueConstraint::NearQuantity {
                source_kind: kind_id(FREQUENCY_INFO_ID),
                limit: Box::new(Quantity::parse_plot_literal("0.2Hz").unwrap()),
                schema: ty.canonical_bytes().unwrap(),
            }],
        )
    };
    let v5 = qualified_near_quantity_type();
    let checked = contract(&v5, MAXIMUM_STRUCTURED_CANONICAL_BYTES).unwrap();
    for computed in [false, true] {
        let bytes = exact_frame(v5.clone(), computed);
        assert_eq!(
            checked.validate(&bytes),
            Err(ValueConstraintRefusal::NearQuantity(
                NearQuantityEvidenceRefusal::UnsupportedRepresentation
            ))
        );
    }
    assert!(contract(&v5, MAXIMUM_STRUCTURED_CANONICAL_BYTES + 1).is_err());
    assert!(contract(&historical(), NEAR_QUANTITY_EVIDENCE_MAX_BYTES).is_err());
    assert!(contract(&near_quantity_type(), NEAR_QUANTITY_EVIDENCE_MAX_BYTES + 1).is_err());
}

#[test]
fn computation_profile_preserves_identity_and_changes_only_arithmetic_output() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_numerical_catalogs(&mut startup, &mut profile).unwrap();
    assert!(startup
        .install_qualified_arithmetic_output(historical())
        .is_err());
    startup
        .install_qualified_arithmetic_output(qualified_near_quantity_type())
        .unwrap();
    for (body, computed) in [(".", false), ("(. + 1Hz)", true)] {
        let source = format!(
            "plot example (\n >> input: Frequency near 0.01Hz\n result: Frequency near 0.2Hz >>\n) = {body}\n"
        );
        let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
        let front = checked.plots[0].checked_front();
        let expected = if computed {
            qualified_near_quantity_type()
        } else {
            near_quantity_type()
        };
        assert_eq!(
            &front.inputs()[0].value_kind,
            near_quantity_type().profile().unwrap().value_kind()
        );
        assert_eq!(
            &front.outputs()[0].value_kind,
            expected.profile().unwrap().value_kind()
        );
        expand_canonical_plot_for_authoring(&checked, "example", &profile).unwrap();
    }
}

#[test]
fn computed_fore_explicitly_selects_the_qualified_schema() {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    startup
        .install_qualified_arithmetic_output(qualified_near_quantity_type())
        .unwrap();

    let source = "plot consumer (\n >> input: Frequency near computed 0.2Hz <= 32768B\n) {\n}\n";
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let front = checked.plots[0].checked_front();
    assert_eq!(
        &front.inputs()[0].value_kind,
        qualified_near_quantity_type()
            .profile()
            .unwrap()
            .value_kind()
    );
}
