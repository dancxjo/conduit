use super::*;

fn requirements() -> MathematicalEnclosureRequirements {
    let mut work = ExactNumericWork::new(NEAR_NUMERICAL_WORK);
    MathematicalEnclosureRequirements {
        maximum_width: ExactRational::ratio(1, 100_000_000_000_000_000, &mut work).unwrap(),
        maximum_leaf_width: ExactRational::ratio(1, 100_000_000_000_000_000_000, &mut work)
            .unwrap(),
        maximum_constant_terms: 32,
        maximum_root_refinements: 64,
        maximum_scratch_payload_bytes: 131072,
        maximum_retained_payload_bytes: 131072,
    }
}
fn wire(symbolic: bool) -> Vec<u8> {
    let mut work = ExactNumericWork::new(NEAR_NUMERICAL_WORK);
    let value = if symbolic {
        MathematicalValue::parse_literal("pi", &mut work).unwrap()
    } else {
        MathematicalValue::rational(ExactRational::ZERO)
    };
    let mut coordinate = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let n = value.encode(&mut coordinate).unwrap();
    let view = MathematicalValueView::decode(&coordinate[..n], &mut work).unwrap();
    let mut bytes = vec![0; MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES];
    let n = encode_mathematical_quantity_value(
        &view,
        Unit::Radian,
        QuantityRole::Linear,
        &mut bytes,
        &mut work,
    )
    .unwrap();
    bytes.truncate(n);
    bytes
}

#[test]
fn replay_requires_the_original_record_and_complete_report_even_for_zero_loss() {
    let requested = Quantity::parse_plot_literal("0.000001rad").unwrap();
    let other = Quantity::parse_plot_literal("0.000002rad").unwrap();
    let consumer =
        RationalQuantity::from_quantity(other, &mut ExactNumericWork::new(NEAR_NUMERICAL_WORK))
            .unwrap();
    let mut producer = EnclosedProducer::prepare(requested, requirements()).unwrap();
    let mut reader = EnclosedConsumer::prepare(requested, consumer, requirements()).unwrap();
    let mut wrong = EnclosedConsumer::prepare(other, consumer, requirements()).unwrap();
    let mut staging = vec![0; LIMITS.total_bytes];
    let mut changed = vec![0; LIMITS.total_bytes];
    assert!(PreparedNearQuantityVerifier::new(
        &conduit_semantic_catalog::enclosed_near_quantity_type()
    )
    .is_err());
    for symbolic in [false, true] {
        let input = wire(symbolic);
        let mut work =
            NumericalReplayWork::new(EnclosedProducer::WORK + 5 * EnclosedConsumer::WORK);
        let guard = crate::allocation_probe::begin();
        let (record, evidence) = producer.produce(&input, &mut staging, &mut work).unwrap();
        assert!(!evidence.is_empty());
        let expected = if symbolic {
            std::f32::consts::PI.to_bits()
        } else {
            0
        };
        let mut short = NumericalReplayWork::new(EnclosedConsumer::WORK - 1);
        assert_eq!(
            reader.verify(&input, record, evidence, &mut short),
            Err(EnclosedRefusal::Work)
        );
        assert_eq!(short.remaining(), EnclosedConsumer::WORK - 1);
        assert_eq!(
            reader
                .verify(&input, record, evidence, &mut work)
                .unwrap()
                .bits(),
            expected
        );
        assert!(matches!(
            reader.verify(&input, record, &[], &mut work),
            Err(EnclosedRefusal::Evidence(_))
        ));
        changed[..evidence.len()].copy_from_slice(evidence);
        changed[evidence.len() / 2] ^= 1;
        assert!(matches!(
            reader.verify(&input, record, &changed[..evidence.len()], &mut work),
            Err(EnclosedRefusal::Evidence(_))
        ));
        assert_eq!(
            wrong.verify(&input, record, evidence, &mut work),
            Err(EnclosedRefusal::Policy)
        );
        assert_eq!(
            reader
                .verify(&input, record, evidence, &mut work)
                .unwrap()
                .bits(),
            expected
        );
        assert_eq!(work.remaining(), 0);
        assert_eq!(guard.finish(), 0);
    }
}
