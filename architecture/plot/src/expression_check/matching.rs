//! Verify exhaustive dispatch and type the current value within each arm.
use super::*;
use crate::ExpressionMatchArm;

pub(super) fn infer_match(
    scrutinee: &ExpressionSyntax,
    arms: &[ExpressionMatchArm],
    span: Span,
    expected: Option<&CheckedExpressionType>,
    context: &ExpressionTypeContext<'_>,
    node_types: &mut Vec<CheckedExpressionNodeType>,
) -> Result<CheckedExpressionType, ExpressionTypeDiagnostic> {
    let ty = infer(scrutinee, None, context, node_types)?;
    let variant = ty
        .structured_info_type_with(context.structured_types)
        .map_err(|_| ExpressionTypeDiagnostic {
            span: scrutinee.span(),
            message: "match requires an exact variant Type".into(),
        })?;
    let StructuredInfoTypeShape::Variant { cases, schema } = variant.shape() else {
        return refuse(scrutinee.span(), "match requires a closed variant");
    };
    let owner = schema
        .as_str()
        .strip_prefix("type/")
        .and_then(|value| value.rsplit_once('@'))
        .map(|(owner, _)| owner);
    let mut seen = BTreeSet::new();
    let mut result = expected.cloned();
    for arm in arms {
        if Some(arm.owner.text.as_str()) != owner {
            return refuse(arm.owner.span, "match arm names a different variant Type");
        }
        if !seen.insert(arm.case.text.as_str()) {
            return refuse(arm.case.span, "duplicate variant expression arm");
        }
        let Some(case) = cases.iter().find(|case| case.tag() == arm.case.text) else {
            return refuse(arm.case.span, "match arm names an unknown variant case");
        };
        let input = structures::member(case.payload_type());
        if input
            .value_kind()
            .is_some_and(|kind| kind.as_str() == conduit_core::EMPTY_INFO_ID)
            && reads_current(&arm.body)
        {
            return refuse(arm.body.span(), "empty variant arm has no payload to read");
        }
        let nested = ExpressionTypeContext {
            input: &input,
            ..*context
        };
        let actual = infer(&arm.body, result.as_ref(), &nested, node_types)?;
        if let Some(expected) = &result {
            require(
                actual,
                expected,
                arm.body.span(),
                "match arms must have one exact result Type",
            )?;
        } else {
            result = Some(actual);
        }
    }
    if seen.len() != cases.len() || arms.is_empty() {
        let missing = cases
            .iter()
            .filter(|case| !seen.contains(case.tag()))
            .map(|case| match owner {
                Some(owner) => format!("[{owner}.{}]", case.tag()),
                None => format!("[{}]", case.tag()),
            })
            .collect::<Vec<_>>()
            .join(", ");
        return refuse(
            span,
            &format!(
                "variant expression must name every case exactly once: expected {} arms, found {}; add {}",
                cases.len(),
                seen.len(),
                missing,
            ),
        );
    }
    result.ok_or_else(|| ExpressionTypeDiagnostic {
        span,
        message: "match requires a result Type".into(),
    })
}

fn reads_current(node: &ExpressionSyntax) -> bool {
    use ExpressionSyntax as E;
    match node {
        E::Input(_) => true,
        E::Match { scrutinee, .. } => reads_current(scrutinee),
        E::Projection { value, .. }
        | E::Unary { operand: value, .. }
        | E::Variant { payload: value, .. } => reads_current(value),
        E::Binding {
            initializer: left,
            body: right,
            ..
        }
        | E::Binary { left, right, .. } => reads_current(left) || reads_current(right),
        E::Conditional {
            condition,
            when_true,
            when_false,
            ..
        } => [condition, when_true, when_false]
            .into_iter()
            .any(|value| reads_current(value)),
        E::Tuple { values, .. }
        | E::Collection { values, .. }
        | E::SemanticCall {
            arguments: values, ..
        } => values.iter().any(reads_current),
        E::Record { fields, .. } => fields.iter().any(|field| reads_current(&field.value)),
        E::Atomic(_) | E::TypedGlyphLiteral(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
        ProfileCatalog, StartupCatalog,
    };
    use alloc::{string::String, vec::Vec};

    const SOURCE: &str =
        include_str!("../../../../bodies/pete/plots/energy-classification.conduit");

    fn expand(source: &str) -> Result<(), String> {
        let parsed = parse_syntax_document(source);
        assert_eq!(parsed.round_trip(), source);
        let checked = check_syntax_document(&parsed, &StartupCatalog::new())
            .map_err(|errors| format!("{errors:?}"))?;
        expand_canonical_plot_for_authoring(
            &checked,
            "pete/classify-energy",
            &ProfileCatalog::new(),
        )
        .map_err(|error| error.message)?;
        Ok(())
    }

    #[test]
    fn requires_exact_exhaustive_arms_with_payload_scope() {
        expand(SOURCE).unwrap();
        for (needle, replacement, message) in [
            (
                "[EnergyReserve.absent] >> EnergyClassification.unknown",
                "",
                "expected 2 arms, found 1; add [EnergyReserve.absent]",
            ),
            (
                "[EnergyReserve.measured]",
                "[EnergyReserve.absent]",
                "duplicate variant expression arm",
            ),
            (
                "[EnergyReserve.measured]",
                "[EnergyReserve.other]",
                "unknown variant case",
            ),
            (
                "[EnergyReserve.measured]",
                "[EnergyClassification.measured]",
                "different variant Type",
            ),
            (
                "[EnergyReserve.absent] >> EnergyClassification.unknown",
                "[EnergyReserve.absent] >> .",
                "no payload",
            ),
        ] {
            let malformed = SOURCE.replace(needle, replacement);
            assert_ne!(malformed, SOURCE);
            let error = expand(&malformed).unwrap_err();
            assert!(error.contains(message), "{error}");
            if replacement.is_empty() {
                assert!(error.contains("pure expression at 28:"), "{error}");
            }
        }
    }

    #[test]
    fn portable_dispatch_executes_only_the_selected_arm() {
        use crate::{
            PortableExpressionOperation, PortableExpressionProgram,
            PreparedPortableExpressionEvaluator,
        };
        use conduit_core::{ConfigurationValue, StructuredInfoTypeShape, StructuredInfoValue};

        let source = "type Operand =\n    absent\n    | present I32\nplot compute (\n >> value: Operand\n result: I32 >>\n) = (. >> ? { [Operand.absent] >> 7 [Operand.present] >> (10 / .) })\n";
        let checked =
            check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new()).unwrap();
        let expanded =
            expand_canonical_plot_for_authoring(&checked, "compute", &ProfileCatalog::new())
                .unwrap();
        let ConfigurationValue::Text(hex) = &expanded.expanded.gears[0].configuration[0].value
        else {
            panic!("portable program");
        };
        let mut program = PortableExpressionProgram::from_canonical_hex(hex).unwrap();
        let mut prepared = PreparedPortableExpressionEvaluator::new(&program).unwrap();
        let StructuredInfoTypeShape::Variant { cases, .. } = program.input_type.shape() else {
            panic!("selector input");
        };
        for (tag, bytes, expected) in [
            ("absent", Vec::new(), Some(7_i32)),
            ("present", 0_i32.to_le_bytes().to_vec(), None),
            ("present", 2_i32.to_le_bytes().to_vec(), Some(5_i32)),
            ("absent", Vec::new(), Some(7_i32)),
        ] {
            let case = cases.iter().find(|case| case.tag() == tag).unwrap();
            let payload = StructuredInfoValue::leaf(case.payload_type().clone(), bytes).unwrap();
            let input = StructuredInfoValue::variant(program.input_type.clone(), tag, payload)
                .unwrap()
                .canonical_bytes()
                .unwrap();
            match expected {
                Some(value) => {
                    assert_eq!(program.evaluate(&input).unwrap(), value.to_le_bytes());
                    assert_eq!(prepared.evaluate(&input).unwrap(), value.to_le_bytes());
                }
                None => {
                    assert!(program.evaluate(&input).is_err());
                    assert!(prepared.evaluate(&input).is_err());
                }
            }
        }

        let PortableExpressionOperation::Match { arms, .. } = &mut program.root.operation else {
            panic!("portable selector");
        };
        arms[1].0 = arms[0].0.clone();
        let duplicate = program.canonical_bytes().unwrap();
        assert!(PortableExpressionProgram::from_canonical_bytes(&duplicate).is_err());
    }
}
