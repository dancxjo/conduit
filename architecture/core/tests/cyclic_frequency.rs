use conduit_core::*;
use CyclicFrequencyRefusal as R;
#[path = "common/numerical_allocation.rs"]
mod allocation_probe;
fn work() -> ExactNumericWork {
    ExactNumericWork::new(200_000_000)
}
fn ratio(n: i128, d: i128) -> ExactRational {
    ExactRational::ratio(n, d, &mut work()).unwrap()
}
fn convert(input: &[u8], unit: Unit) -> (Vec<u8>, Vec<u8>) {
    let mut op = PreparedCyclicFrequency::new(500000).unwrap();
    let mut result = vec![0; MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES];
    let mut proof = vec![0; ANGULAR_FREQUENCY_EVIDENCE_MAX_BYTES];
    let ((n, m), allocations) = allocation_probe::observe(|| {
        let sizes = op
            .execute(input, unit, &mut result, &mut proof, &mut work())
            .unwrap();
        op.verify(
            input,
            unit,
            &result[..sizes.0],
            &proof[..sizes.1],
            &mut work(),
        )
        .unwrap();
        sizes
    });
    assert_eq!(allocations, 0);
    result.truncate(n);
    proof.truncate(m);
    (result, proof)
}
fn input(literal: &str) -> Vec<u8> {
    Quantity::parse_plot_literal(literal)
        .unwrap()
        .encode()
        .to_vec()
}
#[test]
fn signed_linear_law_preserves_canonical_rate_and_source_identity() {
    let a = convert(&input("1Hz"), Unit::RadianPerSecond);
    let b = convert(&input("1000mHz"), Unit::RadianPerSecond);
    assert_eq!(a.0, b.0);
    assert_ne!(a.1, b.1);
    for (literal, hz) in [("0.5kHz", 500), ("-2Hz", -2), ("0Hz", 0)] {
        let source = input(literal);
        let (turns, _) = convert(&source, Unit::TurnPerSecond);
        let q = QuantityValueProfile::Exact
            .decode(BUILTIN_ANGULAR_FREQUENCY_INFO_ID, &turns, &mut work())
            .unwrap();
        assert_eq!(q.unit(), Unit::TurnPerSecond);
        assert_eq!(
            q.rational(&mut work()).unwrap().coordinate(),
            ExactRational::from_i128(hz)
        );
        let (rad, _) = convert(&source, Unit::RadianPerSecond);
        let value = MathematicalQuantityView::decode(&rad, &mut work()).unwrap();
        assert_eq!(value.unit(), Unit::RadianPerSecond);
        if hz == 0 {
            assert_eq!(
                value.coordinate().as_rational(&mut work()).unwrap(),
                Some(ExactRational::ZERO)
            );
        } else {
            assert_eq!(
                value
                    .coordinate()
                    .rational_pi_coefficient(&mut work())
                    .unwrap(),
                Some(ExactRational::from_i128(2 * hz))
            );
        }
    }
    let mut source = vec![0; QUANTITY_VALUE_MAX_ENCODED_BYTES];
    let n = encode_rational_quantity_value(
        RationalQuantity::new(ratio(1, 3), Unit::Hertz, QuantityRole::Linear).unwrap(),
        &mut source,
    )
    .unwrap();
    let (rad, _) = convert(&source[..n], Unit::RadianPerSecond);
    assert_eq!(
        MathematicalQuantityView::decode(&rad, &mut work())
            .unwrap()
            .coordinate()
            .rational_pi_coefficient(&mut work())
            .unwrap(),
        Some(ratio(2, 3))
    );
}
#[test]
fn generic_retag_reverse_wrong_family_and_unselected_units_refuse() {
    let source = input("1Hz");
    let mut ordinary = PreparedQuantityCoordinateConversion::new(500000, 200_000_000).unwrap();
    let mut out = vec![0; MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES];
    let mut proof = vec![0; ANGULAR_FREQUENCY_EVIDENCE_MAX_BYTES];
    let mut op = PreparedCyclicFrequency::new(500000).unwrap();
    for unit in [Unit::TurnPerSecond, Unit::RadianPerSecond] {
        let reverse = Quantity::new(1, unit).encode();
        assert!(ordinary
            .execute(&source, unit, &mut out, &mut work())
            .is_err());
        assert!(ordinary
            .execute(&reverse, Unit::Hertz, &mut out, &mut work())
            .is_err());
        assert!(matches!(
            op.execute(&reverse, unit, &mut out, &mut proof, &mut work()),
            Err(R::Input(QuantityValueContractRefusal::WrongFamily))
        ));
    }
    let family = QuantityFamilyDefinition::new(
        "UnrelatedRate",
        Unit::Hertz.dimension(),
        QuantityRoles::Linear,
    )
    .unwrap();
    let impostor = Unit::from_definition(
        UnitDefinition::new(family, "unrelated", 1, 0, 1, 0, PrefixPolicy::NONE).unwrap(),
    );
    for unit in [impostor, Unit::Turn, Unit::Second, Unit::Kelvin] {
        assert!(matches!(
            op.execute(
                &Quantity::new(1, unit).encode(),
                Unit::TurnPerSecond,
                &mut out,
                &mut proof,
                &mut work()
            ),
            Err(R::Input(_))
        ));
        assert_eq!(
            op.execute(&source, unit, &mut out, &mut proof, &mut work()),
            Err(R::Unit)
        );
    }
    assert!(Quantity::from_decimal_role(1, 0, Unit::Hertz, QuantityRole::Delta).is_err());
    assert!(Quantity::from_decimal_role(1, 0, Unit::TurnPerSecond, QuantityRole::Point).is_err());
}
#[test]
fn foreign_evidence_and_one_short_buffers_cannot_publish() {
    let source = input("0.5kHz");
    let unit = Unit::RadianPerSecond;
    let (result, proof) = convert(&source, unit);
    let mut op = PreparedCyclicFrequency::new(500000).unwrap();
    assert!(op
        .verify(&input("500Hz"), unit, &result, &proof, &mut work())
        .is_err());
    assert_eq!(
        op.verify(&source, Unit::TurnPerSecond, &result, &proof, &mut work()),
        Err(R::ForeignResult)
    );
    for index in [
        0,
        CYCLIC_TO_ANGULAR_LAW.len(),
        proof.len() / 2,
        proof.len() - 1,
    ] {
        let mut forged = proof.clone();
        forged[index] ^= 1;
        assert_eq!(
            op.verify(&source, unit, &result, &forged, &mut work()),
            Err(R::Evidence)
        );
    }
    for (a, b, why) in [(1, 0, R::Output), (0, 1, R::Evidence)] {
        let mut output = vec![0x55; result.len() - a];
        let mut evidence = vec![0x66; proof.len() - b];
        assert_eq!(
            op.execute(&source, unit, &mut output, &mut evidence, &mut work()),
            Err(why)
        );
        assert!(output.iter().all(|b| *b == 0x55) && evidence.iter().all(|b| *b == 0x66));
    }
    assert!(op
        .execute(
            &source,
            unit,
            &mut [],
            &mut [],
            &mut ExactNumericWork::new(0)
        )
        .is_err());
    assert!(PreparedCyclicFrequency::new(1).is_err());
}

#[test]
fn numeric_projection_requires_its_own_tolerance() {
    let unit = Unit::RadianPerSecond;
    let (rad, _) = convert(&input("0.5kHz"), unit);
    let (zero, _) = convert(&input("0Hz"), unit);
    let projector = |limit| {
        PreparedMathematicalQuantityBinary32::new(
            MathematicalEnclosureRequirements {
                maximum_width: ratio(1, 100_000_000_000_000),
                maximum_leaf_width: ratio(1, 100_000_000_000_000_000_000),
                maximum_constant_terms: 32,
                maximum_root_refinements: 64,
                maximum_scratch_payload_bytes: 131072,
                maximum_retained_payload_bytes: 131072,
            },
            Binary32Rounding::NearestTiesEven,
            RationalQuantity::new(limit, unit, QuantityRole::Linear).unwrap(),
            200_000_000,
        )
        .unwrap()
    };
    let mut exact = projector(ExactRational::ZERO);
    assert!(matches!(
        exact.execute(&rad, &mut work()),
        Err(MathematicalQuantityBinary32Refusal::Rounding(
            QuantityBinary32ProjectionRefusal::Numeric(Binary32Refusal::ToleranceExceeded)
        ))
    ));
    assert_eq!(
        exact
            .execute(&zero, &mut work())
            .unwrap()
            .target()
            .coordinate()
            .bits(),
        0
    );
    let mut near = projector(ratio(1, 1000));
    let receipt = near.execute(&rad, &mut work()).unwrap();
    assert_eq!(receipt.source().encoded(), rad);
    assert_eq!(receipt.target().unit(), unit);
    assert!(matches!(
        receipt.error(),
        Binary32ErrorClaim::CertifiedBound(_)
    ));
}
