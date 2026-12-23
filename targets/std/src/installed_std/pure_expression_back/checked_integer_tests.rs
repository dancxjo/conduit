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
