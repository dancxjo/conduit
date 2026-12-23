use super::*;
use conduit_plot::{BinaryOperator as Binary, PortableExpressionEvaluationRefusal as Refusal};

fn literal(n: u8) -> Node {
    Node {
        value_type: octet(),
        operation: Operation::Literal(n.to_string()),
    }
}

fn arithmetic(operator: Binary, rhs: u8) -> Node {
    Node {
        value_type: octet(),
        operation: Operation::Binary {
            operator,
            proven: true,
            left: Box::new(input()),
            right: Box::new(literal(rhs)),
        },
    }
}

#[test]
fn checked_integer_profile_preserves_source_and_refuses_unwitnessed_hints() {
    for (operator, rhs, bad, wrapped) in [
        (Binary::Add, 1, 255, 0),
        (Binary::Subtract, 1, 0, 255),
        (Binary::Multiply, 2, 128, 0),
    ] {
        let source = program(arithmetic(operator, rhs));
        let bytes = source.canonical_bytes().unwrap();
        let mut checked = Evaluator::new_checked_arithmetic(&source).unwrap();
        let mut original = Evaluator::new(&source).unwrap();
        assert_eq!(original.evaluate(&[bad]).unwrap(), &[wrapped]);
        let expected = original.evaluate(&[7]).unwrap();
        assert_eq!(
            allocation::allocations(|| {
                for _ in 0..3 {
                    assert!(matches!(checked.evaluate(&[bad]), Err(Refusal::Arithmetic)));
                    assert_eq!(checked.evaluate(&[7]).unwrap(), expected);
                }
            }),
            0
        );
        assert_eq!(source.canonical_bytes().unwrap(), bytes);
    }
}

#[test]
fn optional_match_rebinds_payload_without_restoring_wrapping() {
    let optional = Node {
        value_type: conduit_core::optional_info_type(octet()).unwrap(),
        operation: Operation::Variant {
            tag: "some".into(),
            payload: Box::new(input()),
        },
    };
    let source = program(Node {
        value_type: octet(),
        operation: Operation::Match {
            scrutinee: Box::new(optional),
            arms: vec![
                ("none".into(), literal(0)),
                ("some".into(), arithmetic(Binary::Add, 1)),
            ],
        },
    });
    let mut checked = Evaluator::new_checked_arithmetic(&source).unwrap();
    assert_eq!(checked.evaluate(&[42]).unwrap(), &[43]);
    assert!(matches!(checked.evaluate(&[255]), Err(Refusal::Arithmetic)));
}

#[test]
fn structured_constructors_only_check_the_executed_branch() {
    let row = Type::record(
        kind_id("test/checked-row"),
        vec![StructuredFieldType::new("answer", octet()).unwrap()],
    )
    .unwrap();
    let record = |value| Node {
        value_type: row.clone(),
        operation: Operation::Record(vec![("answer".into(), value)]),
    };
    for operator in [Binary::Divide, Binary::Remainder] {
        let source = program(Node {
            value_type: row.clone(),
            operation: Operation::Conditional {
                condition: Box::new(Node {
                    value_type: Type::leaf(kind_id("value/bool")).unwrap(),
                    operation: Operation::Binary {
                        operator: Binary::Equal,
                        proven: false,
                        left: Box::new(input()),
                        right: Box::new(literal(0)),
                    },
                }),
                when_true: Box::new(record(arithmetic(operator, 0))),
                when_false: Box::new(record(arithmetic(Binary::Add, 1))),
            },
        });
        let expected = source.evaluate(&[8]).unwrap();
        let mut checked = Evaluator::new_checked_arithmetic(&source).unwrap();
        assert_eq!(checked.evaluate(&[8]).unwrap(), expected);
        for n in [0, 255] {
            assert!(matches!(checked.evaluate(&[n]), Err(Refusal::Arithmetic)));
        }
        assert_eq!(checked.evaluate(&[8]).unwrap(), expected);
    }
}
