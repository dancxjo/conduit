//! Independent receiver recomputes a typed interval carrier under admitted bounds.
use conduit_core::*;
#[path = "common/numerical_allocation.rs"]
mod allocation_probe;
use allocation_probe::observe;
type R = MathematicalEnclosureEvidenceRefusal;
fn work() -> ExactNumericWork {
    ExactNumericWork::new(800_000_000)
}
fn q(n: i128, d: i128) -> ExactRational {
    ExactRational::ratio(n, d, &mut work()).unwrap()
}
fn req() -> MathematicalEnclosureRequirements {
    MathematicalEnclosureRequirements {
        maximum_width: q(1, 100_000_000_000_000_000),
        maximum_leaf_width: q(1, 100_000_000_000_000_000_000),
        maximum_constant_terms: 32,
        maximum_root_refinements: 64,
        maximum_scratch_payload_bytes: 131072,
        maximum_retained_payload_bytes: 131072,
    }
}
fn schema(name: &str) -> StructuredInfoType {
    let ty = StructuredInfoType::leaf(kind_id(MATHEMATICAL_VALUE_ID)).unwrap();
    StructuredInfoType::record(
        kind_id(name),
        ["lower", "maximum-width", "source", "upper", "width"]
            .into_iter()
            .map(|n| StructuredFieldType::new(n, ty.clone()).unwrap())
            .collect(),
    )
    .unwrap()
}
fn bytes(value: &MathematicalValue) -> Vec<u8> {
    let mut out = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let n = value.encode(&mut out).unwrap();
    out.truncate(n);
    out
}
fn pi() -> MathematicalValue {
    MathematicalValue::parse_literal("pi", &mut work()).unwrap()
}
fn envelope(
    ty: &StructuredInfoType,
    source: &MathematicalValue,
    override_number: Option<(&str, ExactRational)>,
) -> Vec<u8> {
    let p = PreparedMathematicalEnclosure::prepare(source, req(), &mut work()).unwrap();
    let leaf = StructuredInfoType::leaf(kind_id(MATHEMATICAL_VALUE_ID)).unwrap();
    let values = [
        ("lower", p.target().lower()),
        ("maximum-width", req().maximum_width),
        ("upper", p.target().upper()),
        ("width", p.width()),
    ];
    let mut fields = values
        .into_iter()
        .map(|(n, v)| {
            let v = override_number
                .filter(|(name, _)| *name == n)
                .map_or(v, |(_, value)| value);
            StructuredFieldValue::new(
                n,
                StructuredInfoValue::leaf(leaf.clone(), bytes(&MathematicalValue::rational(v)))
                    .unwrap(),
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    fields.push(
        StructuredFieldValue::new(
            "source",
            StructuredInfoValue::leaf(leaf, bytes(source)).unwrap(),
        )
        .unwrap(),
    );
    StructuredInfoValue::record(ty.clone(), fields)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}
fn verifier(ty: &StructuredInfoType) -> PreparedMathematicalEnclosureVerifier {
    PreparedMathematicalEnclosureVerifier::new(ty, req(), 800_000_000, 131072).unwrap()
}
#[test]
fn independent_receiver_admits_weaker_width_but_refuses_tightening_and_changed_claims() {
    let ty = schema("test/enclosure@1");
    let source = pi();
    let source_bytes = bytes(&source);
    let encoded = envelope(&ty, &source, None);
    let (mut v, preparation_allocations) = observe(|| verifier(&ty));
    println!("ENCLOSURE_EVIDENCE_PREPARATION allocations={preparation_allocations} retained_payload_bytes={}", v.retained_payload_bytes());
    let capacity = v.retained_payload_bytes();
    let wrong_source = bytes(&MathematicalValue::rational(ExactRational::ONE));
    let lower = envelope(&ty, &source, Some(("lower", ExactRational::ZERO)));
    let upper = envelope(&ty, &source, Some(("upper", ExactRational::ZERO)));
    let false_exact = envelope(&ty, &source, Some(("width", ExactRational::ZERO)));
    let wrong_policy = envelope(&ty, &source, Some(("maximum-width", ExactRational::ONE)));
    let (_, allocations) = observe(|| {
        for _ in 0..2 {
            let mut w = work();
            let checked = v
                .verify(&encoded, q(1, 1000), Some(&source_bytes), &mut w)
                .unwrap();
            assert!(checked.width() != ExactRational::ZERO);
            assert!(w.spent() >= MATHEMATICAL_ENCLOSURE_EVIDENCE_VALIDATION_WORK);
            assert!(matches!(
                v.verify(&encoded, q(1, 1000), Some(&wrong_source), &mut work()),
                Err(R::Enclosure(MathematicalEnclosureRefusal::SourceMismatch))
            ));
            for forged in [&lower, &upper, &false_exact] {
                assert!(matches!(
                    v.verify(forged, q(1, 1000), None, &mut work()),
                    Err(R::Enclosure(MathematicalEnclosureRefusal::InvalidClaim))
                ));
            }
            assert!(matches!(
                v.verify(&encoded, ExactRational::ZERO, None, &mut work()),
                Err(R::InsufficientTolerance)
            ));
            assert!(matches!(
                v.verify(&wrong_policy, ExactRational::ONE, None, &mut work()),
                Err(R::PolicyMismatch)
            ));
        }
    });
    assert_eq!(allocations, 0);
    assert_eq!(v.retained_payload_bytes(), capacity);
}
#[test]
fn schema_extent_storage_and_work_limits_are_independent_and_recoverable() {
    let ty = schema("test/enclosure@1");
    let source = pi();
    let encoded = envelope(&ty, &source, None);
    let mut v = verifier(&ty);
    let foreign = envelope(&schema("foreign/enclosure@1"), &source, None);
    let oversized = vec![0; MATHEMATICAL_ENCLOSURE_EVIDENCE_MAX_BYTES + 1];
    assert!(matches!(
        v.verify(&foreign, ExactRational::ONE, None, &mut work()),
        Err(R::Schema)
    ));
    // A foreign malformed body must not be generically parsed using this
    // profile's allowance for only five mathematical fields.
    assert!(matches!(
        v.verify(
            &foreign[..foreign.len() - 1],
            ExactRational::ONE,
            None,
            &mut work()
        ),
        Err(R::Schema)
    ));
    assert!(matches!(
        v.verify(&oversized, ExactRational::ONE, None, &mut work()),
        Err(R::Extent)
    ));
    assert!(matches!(
        v.verify(
            &encoded[..encoded.len() - 1],
            ExactRational::ONE,
            None,
            &mut work()
        ),
        Err(R::Malformed)
    ));
    assert!(matches!(
        v.verify(&encoded, ExactRational::from_i128(-1), None, &mut work()),
        Err(R::NegativeTolerance)
    ));
    assert!(matches!(
        v.verify(
            &encoded,
            ExactRational::ONE,
            None,
            &mut ExactNumericWork::new(0)
        ),
        Err(R::Numeric(ExactNumericRefusal::WorkLimit))
    ));
    assert!(v
        .verify(&encoded, ExactRational::ONE, None, &mut work())
        .is_ok());
    let exact = v.retained_payload_bytes() as u32;
    assert!(PreparedMathematicalEnclosureVerifier::new(&ty, req(), 800_000_000, exact).is_ok());
    assert!(matches!(
        PreparedMathematicalEnclosureVerifier::new(&ty, req(), 800_000_000, exact - 1),
        Err(R::StorageLimit)
    ));
    assert!(PreparedMathematicalEnclosureVerifier::new(
        &StructuredInfoType::leaf(kind_id(MATHEMATICAL_VALUE_ID)).unwrap(),
        req(),
        800_000_000,
        131072
    )
    .is_err());
    assert!(matches!(
        PreparedMathematicalEnclosureVerifier::new(
            &ty,
            req(),
            MATHEMATICAL_ENCLOSURE_EVIDENCE_VALIDATION_WORK,
            131072
        ),
        Err(R::Numeric(ExactNumericRefusal::WorkLimit))
    ));
    let mut bounded = PreparedMathematicalEnclosureVerifier::new(
        &ty,
        req(),
        MATHEMATICAL_ENCLOSURE_EVIDENCE_VALIDATION_WORK + 1,
        131072,
    )
    .unwrap();
    assert!(matches!(
        bounded.verify(
            &encoded,
            ExactRational::ONE,
            None,
            &mut ExactNumericWork::new(u64::MAX)
        ),
        Err(R::Numeric(ExactNumericRefusal::WorkLimit))
    ));
}

#[test]
fn exact_consumer_accepts_only_recomputed_zero_width() {
    let ty = schema("test/enclosure@1");
    let point = MathematicalValue::rational(q(3, 10));
    let encoded = envelope(&ty, &point, None);
    let mut verifier = verifier(&ty);
    let checked = verifier
        .verify(
            &encoded,
            ExactRational::ZERO,
            Some(&bytes(&point)),
            &mut work(),
        )
        .unwrap();
    assert_eq!(checked.target().lower(), q(3, 10));
    assert_eq!(checked.width(), ExactRational::ZERO);
}

const COMPARISON_WORK: u64 = 1_600_000_000;

fn comparison_work() -> ExactNumericWork {
    ExactNumericWork::new(COMPARISON_WORK)
}

fn comparison_input<'a>(
    envelope: &'a [u8],
    expected_source: &'a [u8],
) -> EnclosureComparisonInput<'a> {
    EnclosureComparisonInput {
        envelope,
        expected_source,
    }
}

#[test]
fn comparison_distinguishes_identity_equality_and_inclusive_thresholds() {
    use EnclosureComparison as O;
    use EnclosureComparisonPolicy as P;
    use EnclosureCorrelation::{Independent, SameCanonicalSource};
    let ty = schema("test/enclosure@1");
    let pi = pi();
    let interval = PreparedMathematicalEnclosure::prepare(&pi, req(), &mut comparison_work())
        .unwrap()
        .target();
    let midpoint = interval
        .lower()
        .checked_add(interval.upper(), &mut comparison_work())
        .unwrap()
        .checked_divide(q(2, 1), &mut comparison_work())
        .unwrap();
    let pi_frame = envelope(&ty, &pi, None);
    let pi_source = bytes(&pi);
    let zero = MathematicalValue::rational(ExactRational::ZERO);
    let zero_frame = envelope(&ty, &zero, None);
    let zero_source = bytes(&zero);
    let compare = |policy, a, b| {
        PreparedEnclosureComparison::new(
            verifier(&ty),
            verifier(&ty),
            [ExactRational::ONE; 2],
            COMPARISON_WORK,
            policy,
        )
        .unwrap()
        .compare(a, b, &mut comparison_work())
    };
    let a = || comparison_input(&pi_frame, &pi_source);
    let b = || comparison_input(&zero_frame, &zero_source);
    assert_eq!(
        compare(P::SourceByteIdentity, a(), a()),
        Ok(O::IdenticalSourceBytes)
    );
    assert_eq!(
        compare(P::SourceByteIdentity, a(), b()),
        Ok(O::DifferentSourceBytes)
    );
    assert_eq!(
        compare(P::MathematicalEquality(Independent), a(), a()),
        Ok(O::Indeterminate)
    );
    assert_eq!(
        compare(P::MathematicalEquality(SameCanonicalSource), a(), a()),
        Ok(O::ProvedEqual)
    );
    assert_eq!(
        compare(P::MathematicalEquality(Independent), b(), b()),
        Ok(O::ProvedEqual)
    );
    assert_eq!(
        compare(P::MathematicalEquality(Independent), a(), b()),
        Ok(O::ProvedDifferent)
    );
    assert_eq!(
        compare(P::MathematicalEquality(SameCanonicalSource), a(), b()),
        Err(EnclosureComparisonRefusal::CorrelationMismatch),
    );
    let within = |tolerance| P::WithinAbsoluteTolerance {
        tolerance,
        correlation: Independent,
    };
    assert_eq!(
        compare(within(interval.upper()), a(), b()),
        Ok(O::WithinTolerance)
    );
    assert_eq!(compare(within(midpoint), a(), b()), Ok(O::Indeterminate));
    assert_eq!(compare(within(q(3, 1)), b(), a()), Ok(O::OutsideTolerance));
}

#[test]
fn comparison_requires_both_sources_and_policies_and_meters_replay() {
    use EnclosureComparisonPolicy::MathematicalEquality;
    use EnclosureComparisonRefusal as C;
    use EnclosureCorrelation::Independent;
    let ty = schema("test/enclosure@1");
    let source = pi();
    let original = bytes(&source);
    let unrelated = bytes(&MathematicalValue::rational(ExactRational::ONE));
    let valid = envelope(&ty, &source, None);
    let forged = envelope(&ty, &source, Some(("upper", ExactRational::ONE)));
    let changed_policy = envelope(&ty, &source, Some(("maximum-width", ExactRational::ONE)));
    let make = |right, width, work| {
        PreparedEnclosureComparison::new(
            verifier(&ty),
            right,
            [ExactRational::ONE, width],
            work,
            MathematicalEquality(Independent),
        )
        .unwrap()
    };
    let a = || comparison_input(&valid, &original);
    let mut compare = make(verifier(&ty), ExactRational::ONE, COMPARISON_WORK);
    assert_eq!(
        compare.compare(
            a(),
            comparison_input(&valid, &unrelated),
            &mut comparison_work()
        ),
        Err(C::Right(R::Enclosure(
            MathematicalEnclosureRefusal::SourceMismatch
        ))),
    );
    assert_eq!(
        compare.compare(
            a(),
            comparison_input(&forged, &original),
            &mut comparison_work()
        ),
        Err(C::Right(R::Enclosure(
            MathematicalEnclosureRefusal::InvalidClaim
        ))),
    );
    assert_eq!(
        compare.compare(
            comparison_input(&changed_policy, &original),
            a(),
            &mut comparison_work()
        ),
        Err(C::Left(R::PolicyMismatch)),
    );
    let mut narrow = make(verifier(&ty), ExactRational::ZERO, COMPARISON_WORK);
    assert_eq!(
        narrow.compare(a(), a(), &mut comparison_work()),
        Err(C::Right(R::InsufficientTolerance))
    );
    let mut bounded = make(
        verifier(&ty),
        ExactRational::ONE,
        MATHEMATICAL_ENCLOSURE_EVIDENCE_VALIDATION_WORK - 1,
    );
    assert_eq!(
        bounded.compare(a(), a(), &mut comparison_work()),
        Err(C::Left(R::Numeric(ExactNumericRefusal::WorkLimit))),
    );
    let exact_constant_policy = MathematicalEnclosureRequirements {
        maximum_leaf_width: ExactRational::ZERO,
        ..req()
    };
    let exact_verifier =
        PreparedMathematicalEnclosureVerifier::new(&ty, exact_constant_policy, 800_000_000, 131072)
            .unwrap();
    let mut unsupported = make(exact_verifier, ExactRational::ONE, COMPARISON_WORK);
    assert_eq!(
        unsupported.compare(a(), a(), &mut comparison_work()),
        Err(C::UnsupportedSymbolicEnclosure)
    );
    let (outcome, allocations) = observe(|| compare.compare(a(), a(), &mut comparison_work()));
    assert_eq!(outcome, Ok(EnclosureComparison::Indeterminate));
    assert_eq!(allocations, 0);
}

#[test]
fn exact_and_ieee_denotations_can_be_close_without_being_equal() {
    use EnclosureComparison as O;
    use EnclosureComparisonPolicy as P;
    use EnclosureCorrelation::Independent;
    let ty = schema("test/enclosure@1");
    let one_tenth = MathematicalValue::rational(q(1, 10));
    let binary = ExactRational::from_binary64(
        IeeeF64::from_bits(0x3fb9_9999_9999_999a),
        &mut comparison_work(),
    )
    .unwrap();
    let represented = MathematicalValue::rational(binary);
    let a = envelope(&ty, &one_tenth, None);
    let b = envelope(&ty, &represented, None);
    let sa = bytes(&one_tenth);
    let sb = bytes(&represented);
    let compare = |policy| {
        PreparedEnclosureComparison::new(
            verifier(&ty),
            verifier(&ty),
            [ExactRational::ZERO; 2],
            COMPARISON_WORK,
            policy,
        )
        .unwrap()
        .compare(
            comparison_input(&a, &sa),
            comparison_input(&b, &sb),
            &mut comparison_work(),
        )
    };
    assert_eq!(
        compare(P::MathematicalEquality(Independent)),
        Ok(O::ProvedDifferent)
    );
    assert_eq!(
        compare(P::WithinAbsoluteTolerance {
            tolerance: q(1, 10_000_000_000_000_000),
            correlation: Independent,
        }),
        Ok(O::WithinTolerance)
    );
}
