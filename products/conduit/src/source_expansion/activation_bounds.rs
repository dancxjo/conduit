//! Correlate authored activation ceilings with the checked finite bounds.
use super::SourceSpan;
use conduit_plot::{
    ActivationCapacity, BackStatement, CheckedSyntaxDocument, PlotSyntax, SyntaxDocument,
};
use serde::Serialize;
use std::{collections::BTreeMap, fmt::Write as _};

#[derive(Debug, Serialize)]
pub(super) struct ActivationBoundView<'a> {
    plot: &'a str,
    checked_plot_id: &'a str,
    gear: &'a str,
    selected_plot: &'a str,
    source_span: SourceSpan,
    authored: &'a str,
    basis: BoundBasis<'a>,
    resolved_maximum_items: u16,
    input_maximum_bytes: u32,
    output_maximum_bytes: u32,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
enum BoundBasis<'a> {
    Explicit,
    Parameter(&'a str),
    CollectionExtent(&'a str),
}

pub(super) fn views<'a>(
    syntax: &'a SyntaxDocument,
    checked: &'a CheckedSyntaxDocument,
) -> Result<Vec<ActivationBoundView<'a>>, String> {
    let mut pending: Vec<&PlotSyntax> = syntax
        .plots()
        .map_err(|diagnostic| diagnostic.message.clone())?
        .iter()
        .collect();
    let mut authored_by_offset = BTreeMap::new();
    while let Some(plot) = pending.pop() {
        pending.extend(&plot.local_plots);
        for statement in &plot.back {
            if let BackStatement::NamedGear(gear) = statement {
                if let Some(activation) = &gear.activation {
                    authored_by_offset.insert(
                        gear.invocation.span.start,
                        (gear.span, activation.capacity()),
                    );
                }
            }
        }
    }

    let mut views = Vec::new();
    for plot in &checked.plots {
        for gear in &plot.gears {
            let (Some(activation), Some(name), Some((span, basis))) = (
                gear.activation.as_ref(),
                gear.name.as_deref(),
                authored_by_offset.get(&gear.source_span.start),
            ) else {
                continue;
            };
            let Some(resolved_maximum_items) = activation.mode.maximum_items() else {
                continue;
            };
            let authored = syntax
                .round_trip()
                .get(span.start..span.end)
                .ok_or_else(|| "checked activation span is outside Source".to_owned())?;
            let basis = match basis {
                ActivationCapacity::Exact(_) => BoundBasis::Explicit,
                ActivationCapacity::Parameter(name) => BoundBasis::Parameter(name),
                ActivationCapacity::CollectionExtent(name) => BoundBasis::CollectionExtent(name),
            };
            views.push(ActivationBoundView {
                plot: &plot.name,
                checked_plot_id: plot.checked_plot_id.as_str(),
                gear: name,
                selected_plot: &activation.selected_plot,
                source_span: (*span).into(),
                authored,
                basis,
                resolved_maximum_items,
                input_maximum_bytes: activation.input_contract.maximum_bytes,
                output_maximum_bytes: activation.output_contract.maximum_bytes,
            });
        }
    }
    Ok(views)
}

pub(super) fn render(bounds: &[ActivationBoundView<'_>], output: &mut String) {
    for bound in bounds {
        let basis = match bound.basis {
            BoundBasis::Explicit => "explicit count".into(),
            BoundBasis::Parameter(name) => format!("value parameter {name}"),
            BoundBasis::CollectionExtent(name) => format!("fixed collection extent of {name}"),
        };
        writeln!(
            output,
            "\nActivation `{}` in `{}` at {}:{}\n  selected Plot: {}\n  maximum items: {} ({})\n  checked Fore bytes: {} input, {} output",
            bound.gear,
            bound.plot,
            bound.source_span.line,
            bound.source_span.column,
            bound.selected_plot,
            bound.resolved_maximum_items,
            basis,
            bound.input_maximum_bytes,
            bound.output_maximum_bytes,
        )
        .expect("writing to String");
    }
}
