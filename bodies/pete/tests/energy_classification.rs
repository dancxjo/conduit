use conduit_core::{
    ConfigurationValue, StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
    StructuredInfoValueShape,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    PortableExpressionProgram, PreparedPortableExpressionEvaluator, ProfileCatalog, StartupCatalog,
};

const SOURCE: &str = include_str!("../plots/energy-classification.conduit");

fn program(source: &str) -> PortableExpressionProgram {
    let checked = check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new())
        .expect("checked portable energy policy");
    let plan = expand_canonical_plot_for_authoring(
        &checked,
        "pete/classify-energy",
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

fn input(program: &PortableExpressionProgram, reserve: i32, critical: i32, low: i32) -> Vec<u8> {
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!("expected checked threshold record");
    };
    let fields = fields
        .iter()
        .map(|field| {
            let value = match field.name() {
                "reserve_permille" => reserve,
                "critical_permille" => critical,
                "low_permille" => low,
                other => panic!("unexpected field {other}"),
            };
            let value =
                StructuredInfoValue::leaf(field.value_type().clone(), value.to_le_bytes().to_vec())
                    .unwrap();
            StructuredFieldValue::new(field.name(), value).unwrap()
        })
        .collect();
    StructuredInfoValue::record(program.input_type.clone(), fields)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}

fn tag(bytes: &[u8]) -> String {
    let value = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
    let StructuredInfoValueShape::Variant { tag, .. } = value.shape() else {
        panic!("expected a bounded energy outcome");
    };
    tag.to_owned()
}

#[test]
fn checked_energy_policy_handles_threshold_boundaries_and_refuses_invalid_profiles() {
    let rule = program(SOURCE);
    let mut prepared = PreparedPortableExpressionEvaluator::new(&rule).unwrap();
    for (reserve, critical, low, expected) in [
        (100, 100, 250, "critical"),
        (101, 100, 250, "low"),
        (250, 100, 250, "low"),
        (251, 100, 250, "nominal"),
        (-1, 100, 250, "invalid_profile"),
        (1_001, 100, 250, "invalid_profile"),
        (100, 251, 250, "invalid_profile"),
    ] {
        let value = input(&rule, reserve, critical, low);
        let reference = rule.evaluate(&value).unwrap();
        assert_eq!(tag(&reference), expected);
        assert_eq!(prepared.evaluate(&value).unwrap(), reference);
    }
}

#[test]
fn changing_the_source_changes_the_policy_with_the_same_evaluator() {
    let original = program(SOURCE);
    let revised = program(&SOURCE.replace(
        ".reserve_permille <= .critical_permille",
        ".reserve_permille < .critical_permille",
    ));
    assert_eq!(original.input_type, revised.input_type);
    assert_eq!(original.output_type, revised.output_type);
    let sample = input(&original, 100, 100, 250);
    for (rule, expected) in [(original, "critical"), (revised, "low")] {
        let mut prepared = PreparedPortableExpressionEvaluator::new(&rule).unwrap();
        assert_eq!(tag(prepared.evaluate(&sample).unwrap()), expected);
    }
}
