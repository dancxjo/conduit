use alloc::{vec, vec::Vec};
use conduit_core::{
    ConfigurationValue, StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
    StructuredInfoValueShape,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    PortableExpressionProgram, PreparedPortableExpressionEvaluator, ProfileCatalog, StartupCatalog,
};

const SOURCE: &str = include_str!("../../episode-item-choice.conduit");

fn program(source: &str) -> PortableExpressionProgram {
    let checked = check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new())
        .expect("checked portable item choice");
    let plan = expand_canonical_plot_for_authoring(
        &checked,
        "retrieval/choose-episode-item",
        &ProfileCatalog::new(),
    )
    .expect("ordinary expression expansion");
    let [gear] = plan.expanded.gears.as_slice() else {
        panic!("the policy should lower to one portable expression");
    };
    let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
        panic!("expected portable expression");
    };
    PortableExpressionProgram::from_canonical_hex(encoded).unwrap()
}

fn input(
    rule: &PortableExpressionProgram,
    best: i32,
    matches: i32,
    human: bool,
    question: bool,
) -> Vec<u8> {
    let StructuredInfoTypeShape::Record { fields, .. } = rule.input_type.shape() else {
        panic!()
    };
    let fields = fields
        .iter()
        .map(|field| {
            let bytes = match field.name() {
                "best" => best.to_le_bytes().to_vec(),
                "matches" => matches.to_le_bytes().to_vec(),
                "human_report" => vec![u8::from(human)],
                "contains_question" => vec![u8::from(question)],
                _ => panic!(),
            };
            StructuredFieldValue::new(
                field.name(),
                StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap(),
            )
            .unwrap()
        })
        .collect();
    StructuredInfoValue::record(rule.input_type.clone(), fields)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}

fn replacement(bytes: &[u8], score: usize) -> Option<usize> {
    let value = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
    let StructuredInfoValueShape::Variant { tag, .. } = value.shape() else {
        panic!()
    };
    match tag {
        "keep" => None,
        "replace" => Some(score),
        "replace_with_zero" => Some(0),
        _ => panic!(),
    }
}

#[test]
fn checked_choice_agrees_with_native_including_zero_ties() {
    let rule = program(SOURCE);
    let mut prepared = PreparedPortableExpressionEvaluator::new(&rule).unwrap();
    for best in [0, 1, 2, 4096] {
        for score in [0, 1, 2, 4096] {
            for human in [false, true] {
                for question in [false, true] {
                    let bytes = input(&rule, best, score, human, question);
                    let expected = super::replacement_score(
                        best as usize,
                        human,
                        || question,
                        || score as usize,
                    );
                    let reference = rule.evaluate(&bytes).unwrap();
                    assert_eq!(prepared.evaluate(&bytes).unwrap(), reference);
                    assert_eq!(replacement(&reference, score as usize), expected);
                }
            }
        }
    }
}

#[test]
fn source_can_prefer_the_earlier_equal_match() {
    let revised = program(&SOURCE.replace(".matches >= .best", ".matches > .best"));
    let mut prepared = PreparedPortableExpressionEvaluator::new(&revised).unwrap();
    let bytes = input(&revised, 2, 2, false, false);
    assert_eq!(replacement(prepared.evaluate(&bytes).unwrap(), 2), None);
    assert_eq!(super::replacement_score(2, false, || false, || 2), Some(2));
}
