use conduit_core::{projection::*, *};

#[test]
fn sine_consumes_the_exact_degree_to_radian_output() {
    let mut work = ExactNumericWork::new(800_000_000);
    let mut converter = PreparedQuantityCoordinateConversion::new(500_000, 200_000_000).unwrap();
    let mut degrees = vec![0; MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES];
    let mut radians = degrees.clone();
    let mut turns = degrees.clone();
    let mut result = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let source = Quantity::parse_plot_literal("0.25turn").unwrap().encode();
    let degree = Quantity::parse_plot_literal("1°").unwrap().unit();
    let first = converter
        .execute(&source, degree, &mut degrees, &mut work)
        .unwrap();
    let degrees = &degrees[..first.encoded_bytes()];
    let value = QuantityValueProfile::Mathematical
        .decode(ANGLE_INFO_ID, degrees, &mut work)
        .unwrap();
    assert_eq!(value.unit(), degree);
    assert_eq!(
        value.rational(&mut work).unwrap().coordinate(),
        ExactRational::from_i128(90)
    );
    let second = converter
        .execute(degrees, Unit::Radian, &mut radians, &mut work)
        .unwrap();
    assert_eq!(second.reference_law(), Some(TURN_RADIAN_REFERENCE_LAW));
    let radians = &radians[..second.encoded_bytes()];
    let pi = MathematicalQuantityView::decode(radians, &mut work).unwrap();
    assert_eq!(
        pi.coordinate().rational_pi_coefficient(&mut work).unwrap(),
        Some(ExactRational::ratio(1, 2, &mut work).unwrap())
    );
    assert_eq!(first.source().encoded(), source);
    assert_eq!(second.source().encoded(), degrees);
    let domain = QuantityCoordinateConversionDomain::new();
    let facts = domain.facts(&second);
    let mut verify = |bytes| {
        let target = QuantityValueProfile::Mathematical
            .decode(ANGLE_INFO_ID, bytes, &mut work)
            .unwrap();
        domain.validate(
            &second,
            Some(&target),
            &facts,
            &[],
            &[],
            ProjectionMechanism::Completed,
        )
    };
    assert!(verify(radians));
    // Same family, role, Unit and representation, different exact angle.
    let mut foreign = vec![0; MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES];
    let other = converter
        .execute(
            &Quantity::parse_plot_literal("0.75turn").unwrap().encode(),
            Unit::Radian,
            &mut foreign,
            &mut ExactNumericWork::new(200_000_000),
        )
        .unwrap()
        .encoded_bytes();
    assert!(!verify(&foreign[..other]));
    check_numeric_projection(radians, degree);
    let mut sine = |bytes: &[u8], unit| {
        converter
            .encode_angle_denotation(
                AngleTrigonometricFunction::Sine,
                bytes,
                unit,
                &mut turns,
                &mut result,
                &mut work,
            )
            .map(|(receipt, n)| {
                assert_eq!(receipt.source().encoded(), bytes);
                assert_eq!(receipt.reference_law(), Some(TURN_RADIAN_REFERENCE_LAW));
                n
            })
    };
    assert!(matches!(
        sine(degrees, Unit::Radian),
        Err(AngleDenotationRefusal::UnexpectedUnit)
    ));
    let length = Quantity::parse_plot_literal("1m").unwrap().encode();
    assert!(matches!(
        sine(&length, Unit::Meter),
        Err(AngleDenotationRefusal::Input(
            QuantityValueContractRefusal::WrongFamily
        ))
    ));
    let n = sine(radians, Unit::Radian).unwrap();
    let answer = MathematicalValueView::decode(&result[..n], &mut work).unwrap();
    assert_eq!(
        answer.as_rational(&mut work).unwrap(),
        Some(ExactRational::ONE)
    );
}

fn check_numeric_projection(radians: &[u8], degree: Unit) {
    let mut work = ExactNumericWork::new(800_000_000);
    let q = |d| ExactRational::ratio(1, d, &mut ExactNumericWork::new(100_000)).unwrap();
    for unit in [degree, Unit::Radian] {
        let mut projector = PreparedMathematicalQuantityBinary32::new(
            MathematicalEnclosureRequirements {
                maximum_width: q(100_000_000_000_000_000),
                maximum_leaf_width: q(100_000_000_000_000_000_000),
                maximum_constant_terms: 32,
                maximum_root_refinements: 64,
                maximum_scratch_payload_bytes: 131072,
                maximum_retained_payload_bytes: 131072,
            },
            Binary32Rounding::NearestTiesEven,
            RationalQuantity::new(q(1_000_000), unit, QuantityRole::Linear).unwrap(),
            200_000_000,
        )
        .unwrap();
        let projection = projector.execute(radians, &mut work);
        if unit == degree {
            assert!(matches!(
                projection,
                Err(MathematicalQuantityBinary32Refusal::PhysicalToleranceMismatch)
            ));
            continue;
        }
        let receipt = projection.unwrap();
        assert_eq!(receipt.source().encoded(), radians);
        assert_eq!(receipt.source().family(), Unit::Radian.family());
        assert_eq!(receipt.target().unit(), Unit::Radian);
        assert_eq!(receipt.target().role(), QuantityRole::Linear);
        assert!(matches!(
            receipt.error(),
            Binary32ErrorClaim::CertifiedBound(_)
        ));
    }
}
