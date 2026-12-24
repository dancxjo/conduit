//! The exact coordinate receipt and the numeric receipt have different claims.
use super::*;
use crate::numerical_host::near_step::enclosed::{requirements, EnclosedConsumer};

fn prove(source: &[u8], unit: Unit, name: &str, limit: &str, bits: u32, exact: bool) {
    let (coordinate, numeric) = execute(source, name, limit, true);
    let target = field(&numeric, "source-wire");
    let value = MathematicalQuantityView::decode(target, &mut work()).unwrap();
    assert_eq!(value.unit(), unit);
    replay_coordinate(source, target, unit, &coordinate);
    let mut frame = field(&coordinate, "projection-evidence-head").to_vec();
    frame.extend_from_slice(field(&coordinate, "projection-evidence-tail"));
    let law = TURN_RADIAN_REFERENCE_LAW.as_bytes();
    let index = frame.windows(law.len()).position(|w| w == law).unwrap();
    frame[index] ^= 1;
    let ids = QuantityCoordinateContentIds::new(source, target, unit);
    let mut verifier = PreparedQuantityCoordinateConversion::new(500000, COORDINATE_WORK).unwrap();
    let mut scratch = vec![0; MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES];
    assert!(matches!(
        verifier.verify_evidence(
            source,
            target,
            QuantityCoordinateConversionPolicy { target_unit: unit },
            COORDINATE_WORK,
            ids.basis(),
            &frame,
            &mut scratch,
            &mut work()
        ),
        Err(QuantityCoordinateReplayRefusal::Evidence(_))
    ));
    let allowance =
        RationalQuantity::from_quantity(Quantity::parse_plot_literal(limit).unwrap(), &mut work())
            .unwrap();
    let mut consumer = PreparedMathematicalNearQuantityVerifier::new(
        &enclosed_near_quantity_type(),
        requirements(),
        Binary32Rounding::NearestTiesEven,
        allowance,
        EnclosedConsumer::WORK,
    )
    .unwrap();
    let bytes = numeric.canonical_bytes().unwrap();
    let guard = crate::allocation_probe::begin();
    let checked = consumer
        .verify(
            &bytes,
            QUANTITY_INFO_ID,
            Some(semantic_digest(QUANTITY_INFO_ID, target)),
            &mut ExactNumericWork::new(EnclosedConsumer::WORK),
        )
        .unwrap();
    assert_eq!(checked.source().encoded(), target);
    assert_eq!(checked.target().bits(), bits);
    assert_eq!(checked.maximum_error() == ExactRational::ZERO, exact);
    assert!(checked
        .maximum_error()
        .checked_compare(allowance.coordinate(), &mut work())
        .unwrap()
        .is_le());
    assert_eq!(guard.finish(), 0);
}

#[test]
fn turn_and_reciprocal_pi_survive_installed_conversion_before_rounding() {
    prove(
        &Quantity::new(1, Unit::Turn).encode(),
        Unit::Radian,
        "rad",
        "0.01rad",
        0x40c9_0fdb,
        false,
    );
    prove(
        &Quantity::new(1, Unit::Radian).encode(),
        Unit::Turn,
        "turn",
        "0.001turn",
        0x3e22_f983,
        false,
    );
}

#[test]
fn pi_radians_cancel_exactly_in_turns_and_degrees() {
    let pi = MathematicalValue::parse_literal("pi", &mut work()).unwrap();
    let mut encoded = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let n = pi.encode(&mut encoded).unwrap();
    let view = MathematicalValueView::decode(&encoded[..n], &mut work()).unwrap();
    let mut source = vec![0; MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES];
    let n = encode_mathematical_quantity_value(
        &view,
        Unit::Radian,
        QuantityRole::Linear,
        &mut source,
        &mut work(),
    )
    .unwrap();
    prove(&source[..n], Unit::Turn, "turn", "0turn", 0x3f00_0000, true);
    prove(&source[..n], Unit::Degree, "°", "0°", 0x4334_0000, true);
}

#[test]
fn authored_angle_scale_is_bound_even_when_the_spelling_is_reused() {
    let source = Quantity::new(1, Unit::Turn).encode();
    let mut units = Vec::new();
    for denominator in [2, 4] {
        let declaration =
            format!("unit arcpart : Angle = {{ reference: rad, scale: 1/{denominator} }}");
        let prepared = prepared_with_declaration(&declaration, "arcpart", "0.01arcpart", true);
        let selected = prepared.1.fragments[0]
            .placements
            .iter()
            .find(|g| g.kind_id.as_str() == MATHEMATICAL_COORDINATES_KIND)
            .unwrap();
        let unit = quantity_coordinate_target(&selected.configuration).unwrap();
        assert!(unit.matches_source_evidence("arcpart"));
        let (coordinate, numeric) = run_prepared(&source, prepared, true);
        let target = field(&numeric, "source-wire");
        let view = MathematicalQuantityView::decode(target, &mut work()).unwrap();
        assert_eq!(view.unit(), unit);
        assert_eq!(
            view.coordinate()
                .rational_pi_coefficient(&mut work())
                .unwrap(),
            Some(ExactRational::from_i128(2 * denominator))
        );
        replay_coordinate(&source, target, unit, &coordinate);
        units.push(unit);
    }
    assert_ne!(units[0], units[1]);
}

#[test]
fn coarse_consumer_refuses_zero_crossing_in_the_delivered_reciprocal() {
    let source = Quantity::new(1, Unit::Radian).encode();
    let (coordinate, numeric) = execute(&source, "turn", "0.001turn", true);
    let target = field(&numeric, "source-wire");
    replay_coordinate(&source, target, Unit::Turn, &coordinate);
    let mut coarse = requirements();
    coarse.maximum_width = ExactRational::from_i128(100);
    coarse.maximum_leaf_width = coarse.maximum_width;
    let mut consumer = PreparedMathematicalQuantityEnclosure::new(coarse, COORDINATE_WORK).unwrap();
    let mut meter = work();
    let guard = crate::allocation_probe::begin();
    assert!(matches!(
        consumer.execute(target, &mut meter),
        Err(MathematicalQuantityEnclosureRefusal::Enclosure(
            MathematicalEnclosureRefusal::DivisorIntervalContainsZero
        ))
    ));
    assert!(meter.spent() > 0);
    assert_eq!(guard.finish(), 0);
}
