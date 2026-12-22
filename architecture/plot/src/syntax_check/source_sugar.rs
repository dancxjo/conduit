//! Link authored sugar to the instances admitted by ordinary checking.
use super::{CheckedCanonicalPlot, PendingSourceSugarExpansion};
use crate::checked_syntax::SourceSugarExpansion;
use crate::prelude::*;
use alloc::collections::BTreeMap;

pub(super) fn bind(
    pending: impl Iterator<Item = PendingSourceSugarExpansion>,
    checked: &[CheckedCanonicalPlot],
    instances: &BTreeMap<String, Vec<String>>,
) -> Vec<SourceSugarExpansion> {
    let checked_by_name = checked
        .iter()
        .map(|plot| (plot.name.as_str(), &plot.checked_plot_id))
        .collect::<BTreeMap<_, _>>();
    let mut expansions = Vec::new();
    for expansion in pending {
        let names = instances
            .get(&expansion.plot)
            .map_or(core::slice::from_ref(&expansion.plot), Vec::as_slice);
        for name in names {
            // Unused templates have no checked instance to report.
            let Some(checked_plot_id) = checked_by_name.get(name.as_str()) else {
                continue;
            };
            expansions.push(SourceSugarExpansion {
                checked_plot_id: (*checked_plot_id).clone(),
                plot: expansion.plot.clone(),
                authored: expansion.authored.clone(),
                source_span: expansion.source_span,
                ordinary_kind: expansion.ordinary_kind.clone(),
                input_ports: expansion.input_ports.clone(),
                output_ports: expansion.output_ports.clone(),
                operand_bindings: expansion.operand_bindings.clone(),
                canonical_replacement: expansion.canonical_replacement.clone(),
            });
        }
    }
    expansions
}
