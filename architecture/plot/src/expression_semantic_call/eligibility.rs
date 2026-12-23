use super::{diagnostic, ExpressionTypeDiagnostic, Span, SpannedText};
use conduit_core::{Kind, PortTemporal, PureExpressionRefusal};

fn explanation(reason: PureExpressionRefusal) -> &'static str {
    use PureExpressionRefusal::*;
    match reason {
        MissingFact(_) => "the semantic contract lacks a required law",
        DuplicateFact(_) => "the semantic contract repeats a required law",
        ExternalEffect => "the call has an external effect",
        TemporalState => "the call uses temporal state",
        TimeDependence => "the call depends on ambient time",
        RandomDependence => "the call depends on ambient randomness",
        ResourceDependence => "the call depends on an ambient resource",
        ResourceAuthority => "the call carries resource authority",
        Suspension => "the call may suspend",
        Variability => "the inputs alone do not guarantee a deterministic result",
        ReplayIneligible => "the contract does not guarantee exact replay",
        BackHostCall => "the Back requires a Host Call",
        BackResource => "the Back requires a resource",
        BackAuthority => "the Back requires authority",
    }
}

pub(super) fn check(
    name: &SpannedText,
    kind: &Kind,
    argument_count: usize,
    span: Span,
) -> Result<(), ExpressionTypeDiagnostic> {
    conduit_core::pure_expression_facts(kind).map_err(|refusal| {
        diagnostic(
            name.span,
            &format!(
                "semantic Kind `{}` is ineligible for pure expression use: {} ({refusal:?})",
                name.text,
                explanation(refusal)
            ),
        )
    })?;
    if kind
        .startup_parameters
        .iter()
        .any(|field| !field.has_default)
    {
        return Err(diagnostic(
            span,
            "semantic call Kind has required startup configuration",
        ));
    }
    if kind.inputs.len() != argument_count {
        return Err(diagnostic(
            span,
            "semantic call argument count does not match its exact Front",
        ));
    }
    if kind.outputs.len() != 1 {
        return Err(diagnostic(
            span,
            "pure semantic call must produce exactly one value",
        ));
    }
    if kind
        .inputs
        .iter()
        .chain(&kind.outputs)
        .any(|port| port.temporal != PortTemporal::Value)
    {
        return Err(diagnostic(
            span,
            "pure semantic call Ports must use one-value temporal contracts",
        ));
    }
    Ok(())
}
