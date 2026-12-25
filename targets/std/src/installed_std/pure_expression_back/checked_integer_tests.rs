//! Inject hostile hints at the installed boundary, without relying on Source
//! checking to keep the invalid path unreachable.
use super::*;
use crate::host_execution::scalar_tape_fixture::prepare_with_offer;
use conduit_plot::{
    PortableExpressionEvaluationRefusal as Refusal, PortableExpressionOperation as Op,
};

#[test]
fn installed_checked_profile_never_wraps_even_with_a_matching_forged_program() {
    for (expression, bad) in [
        (". + 1", u64::MAX),
        (". - 1", 0),
        (". * 2", u64::MAX),
        ("7 / .", 0),
    ] {
        let source = format!("type Answer = {{\n number: U64\n}}\nplot arithmetic (\n >> value: U64\n result: Answer >>\n) = ({{ number: {expression} }})\n");
        let (_, plan, mut program) =
            prepare_with_offer(&source, "arithmetic", |program, temporal| {
                let baseline =
                    conduit_std_offers::pure_expression_std_offer(program, temporal).unwrap();
                automatic_offer(program, baseline).unwrap()
            });
        let mut placement = plan.fragments[0].placements[0].clone();
        let Op::Record(fields) = &mut program.root.operation else {
            panic!("record")
        };
        let Op::Binary { proven, .. } = &mut fields[0].1.operation else {
            panic!("arithmetic")
        };
        *proven = true;
        placement.configuration[0].value =
            ConfigurationValue::Text(program.canonical_hex().unwrap());
        assert!(PureExpressionHost::from_placement(&placement).is_err());
        let baseline =
            conduit_std_offers::pure_expression_std_offer(&program, placement.inputs[0].temporal)
                .unwrap();
        let selected = automatic_offer(&program, baseline).unwrap();
        placement.kind_id = selected.kind_id;
        placement.capability_id = selected.capability_id;
        placement.host_calls = selected.host_calls;
        placement.semantic_contract = selected.semantic_contract;
        placement.realization_properties = selected.realization_properties;
        placement.execution_profile_id = selected.implementation.execution_profile_id;
        placement.artifact_id = selected.implementation.artifact_id;
        assert_eq!(placement.execution_profile_id.as_str(), CHECKED_PROFILE);
        let mut installed = PureExpressionHost::from_placement(&placement).unwrap();
        assert!(matches!(
            installed.execute(&bad.to_le_bytes()),
            Err(Refusal::Arithmetic)
        ));
        let valid = 7u64.to_le_bytes();
        assert_eq!(
            installed.execute(&valid).unwrap(),
            program.evaluate(&valid).unwrap()
        );
        placement.execution_profile_id = conduit_std_offers::PURE_EXPRESSION_STD_PROFILE.into();
        placement.artifact_id = conduit_std_offers::PURE_EXPRESSION_STD_ARTIFACT.into();
        assert!(PureExpressionHost::from_placement(&placement).is_err());
    }
}

#[test]
fn installed_native_profile_rechecks_declarations_and_both_value_boundaries() {
    use conduit_core::{
        StructuredFieldValue as Field, StructuredInfoTypeShape, StructuredInfoValue as Value,
    };
    use conduit_plot::{check_syntax_document, parse_syntax_document, StartupCatalog};
    let source="type Positive = {\n number: U64\n where .number > 0\n}\nplot repeat (\n >> value: Positive\n result: Positive >>\n) = (.)\n";
    let doc =
        check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new()).unwrap();
    let (_, plan, program) = prepare_with_offer(source, "repeat", |program, temporal| {
        let baseline = conduit_std_offers::pure_expression_std_offer(program, temporal).unwrap();
        native::offer(
            program,
            baseline,
            &[doc.native_law_witness("Positive").unwrap()],
        )
        .unwrap()
    });
    let fragment = &plan.fragments[0];
    let docs = documents(fragment).unwrap();
    let mut hosts = prepare_hosts(&docs, fragment).unwrap();
    let host = hosts[0].as_mut().unwrap();
    let bytes = |number: u64| {
        let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
            panic!("record")
        };
        let field = Field::new(
            "number",
            Value::leaf(
                fields[0].value_type().clone(),
                number.to_le_bytes().to_vec(),
            )
            .unwrap(),
        )
        .unwrap();
        Value::record(program.input_type.clone(), vec![field])
            .unwrap()
            .canonical_bytes()
            .unwrap()
    };
    let good = bytes(1);
    assert_eq!(host.execute(&good).unwrap(), good);
    let invalid = bytes(0);
    assert!(matches!(host.execute(&invalid), Err(Refusal::InvalidInput)));
    assert!(native::admit(
        host.guards.as_mut().unwrap().output.as_mut().unwrap(),
        &invalid
    )
    .is_err());
    let mut placement = fragment.placements[0].clone();
    placement.realization_properties.clear();
    assert!(budget(&placement).is_err());
    let mut placement = fragment.placements[0].clone();
    placement.execution_profile_id = CHECKED_PROFILE.into();
    assert!(budget(&placement).is_err());
}

#[test]
fn installed_numerical_result_member_must_match_the_planned_program_identity() {
    use conduit_plot::PortableExpressionProjection as Member;
    let source = format!("{}\nplot endpoint (\n >> value: NumericalResult\n result: MathematicalValue <= 33059B >>\n) = (.lower)\n", conduit_semantic_catalog::NUMERICAL_TYPES_SOURCE);
    let (_, plan, mut program) = prepare_with_offer(&source, "endpoint", |program, temporal| {
        let baseline = conduit_std_offers::pure_expression_std_offer(program, temporal).unwrap();
        automatic_offer(program, baseline).unwrap()
    });
    let mut placement = plan.fragments[0].placements[0].clone();
    let original = placement.clone();
    assert!(budget(&original).is_ok());
    let Op::Projection { member, .. } = &mut program.root.operation else {
        panic!("projection")
    };
    *member = Member::Field("upper".into());
    placement.configuration[0].value = ConfigurationValue::Text(program.canonical_hex().unwrap());
    assert!(budget(&placement).is_err());
    placement = original;
    placement.realization_properties.clear();
    assert!(budget(&placement).is_err());
}
