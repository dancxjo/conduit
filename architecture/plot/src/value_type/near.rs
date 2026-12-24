//! One absolute physical Fore qualification, carried by the evidence Type.
use super::*;
use conduit_core::{Quantity, StructuredInfoRefusal, StructuredInfoType, ValueConstraint};

pub(super) fn qualification(
    source: &str,
    catalog: &StartupCatalog,
) -> Result<Option<(StructuredInfoType, ValueConstraint)>, StructuredInfoRefusal> {
    let Some((base, tolerance)) = crate::surface_lex::split_near_qualification(source) else {
        return Ok(None);
    };
    // Exactly one absolute qualification. Optional and Flow qualification need
    // their own admitted carrying contract and are not silently unwrapped.
    if base.trim().is_empty()
        || crate::surface_lex::split_near_qualification(tolerance).is_some()
        || tolerance.trim().is_empty()
    {
        return Err(StructuredInfoRefusal::WrongType);
    }
    let source_kind = checked_value_kind(base.trim(), catalog)?;
    let tolerance = tolerance.trim();
    let (schema_name, tolerance, maximum_bytes) = match tolerance.split_once(char::is_whitespace) {
        Some(("computed", limit)) => (
            COMPUTED_OUTPUT,
            limit.trim(),
            conduit_core::MAXIMUM_STRUCTURED_CANONICAL_BYTES,
        ),
        _ => (
            "NearQuantity",
            tolerance,
            conduit_core::NEAR_QUANTITY_EVIDENCE_MAX_BYTES,
        ),
    };
    let limit =
        Quantity::parse_plot_literal(tolerance).map_err(|_| StructuredInfoRefusal::WrongType)?;
    let schema = catalog
        .structured_type(schema_name)
        .ok_or(StructuredInfoRefusal::WrongType)?
        .clone();
    let constraint = ValueConstraint::NearQuantity {
        source_kind,
        limit: alloc::boxed::Box::new(limit),
        schema: schema.canonical_bytes()?,
    };
    CheckedValueContract::new(
        schema.profile()?.value_kind().clone(),
        maximum_bytes as u32,
        alloc::vec![constraint.clone()],
    )
    .map_err(|_| StructuredInfoRefusal::WrongType)?;
    Ok(Some((schema, constraint)))
}

pub(super) fn checked_refinements(
    source_type: &str,
    refinements: &[crate::ValueRefinement],
    maximum_bytes: Option<u64>,
    value_kind: &KindId,
    span: crate::Span,
    catalog: &StartupCatalog,
) -> Result<(u32, Vec<ValueConstraint>), SyntaxCheckDiagnostic> {
    let (maximum, mut constraints) = super::refinement::checked_refinements(
        refinements,
        maximum_bytes,
        value_kind,
        span,
        catalog,
    )?;
    let near = qualification(source_type, catalog).map_err(|_| SyntaxCheckDiagnostic {
        code: "CND-FRM-057", span,
        message: "near requires one nonnegative absolute physical tolerance compatible with its source Type".into(),
    })?;
    if let Some((_, constraint)) = near {
        if !refinements.is_empty() {
            return Err(SyntaxCheckDiagnostic {
                code: "CND-FRM-057",
                span,
                message: "near cannot be combined with another value refinement in this profile"
                    .into(),
            });
        }
        constraints.push(constraint);
    }
    Ok((maximum, constraints))
}

// The computed qualifier opts into this schema without exposing its registry key.
// Plain near keeps its existing direct evidence schema.
const COMPUTED_OUTPUT: &str = "@qualified-arithmetic-output";
impl StartupCatalog {
    pub fn install_qualified_arithmetic_output(
        &mut self,
        ty: StructuredInfoType,
    ) -> Result<(), alloc::string::String> {
        if !conduit_core::PreparedReportedNearVerifier::supports_computation(&ty) {
            return Err("qualified arithmetic requires a computation evidence schema".into());
        }
        self.ensure_structured_type(COMPUTED_OUTPUT, ty)
    }
}

pub(super) fn bind_arithmetic_output(
    plot: &PlotSyntax,
    port: &str,
    kind: &mut KindId,
    constraints: &mut [ValueConstraint],
    catalog: &StartupCatalog,
) -> Result<(), StructuredInfoRefusal> {
    use crate::{BackStatement, CordStage, ExpressionSyntax};
    let [ValueConstraint::NearQuantity { schema, .. }] = constraints else {
        return Ok(());
    };
    let Some(output) = catalog.structured_type(COMPUTED_OUTPUT) else {
        return Ok(());
    };
    // Inspect the canonical Cord, never the optional expression-body spelling.
    let arithmetic=plot.back.iter().any(|statement|{
        let BackStatement::Cord(cord)=statement else{return false;};
        matches!(cord.stages.as_slice(), [..,CordStage::PureExpression(expr),CordStage::Reference(end)]
            if end.text==port && matches!(expr.syntax,ExpressionSyntax::Binary{..}|ExpressionSyntax::Unary{..}))
    });
    if arithmetic {
        *kind = output.profile()?.value_kind().clone();
        *schema = output.canonical_bytes()?;
    }
    Ok(())
}
