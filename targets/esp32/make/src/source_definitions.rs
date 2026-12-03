//! Explicit checked-workset metadata fabrication, not initialized execution.
//! Root owns checked Source, selected implementation facts and preparation
//! storage. Image extents are transport bounds, never a heap or authority grant.
use conduit_core::ExpandedPlotId;
use conduit_embedded_build::{
    prepare_selected_software, PreparedSoftwareOffer, SelectedSoftwareBounds, SelectedSoftwareOffer,
};
use conduit_plot::ExpandedAuthoringPlot;

/// One exact ordered entry selection. Node ordinals/configuration and offer
/// eligibility are checked by the shared preparation owner.
pub struct SourceDefinitionSelection<'a> {
    pub entry: usize,
    pub expanded_plot_id: &'a ExpandedPlotId,
    pub software: &'a [SelectedSoftwareOffer<'a>],
}
#[derive(Clone, Copy)]
pub struct SourceDefinitionBounds {
    pub maximum_entries: usize,
    pub software: SelectedSoftwareBounds,
    pub maximum_total_image_bytes: usize,
    pub maximum_total_expanded_bytes: usize,
}
/// Borrows the original checked expansion; no reconstructed Source or emitted
/// execution ABI can replace its Source/checked/expanded identities.
pub struct PreparedSourceDefinition<'a> {
    pub entry: usize,
    pub source: &'a ExpandedAuthoringPlot,
    pub software: Vec<PreparedSoftwareOffer<'a>>,
}

/// Prepare every explicitly selected entry or publish no result. No default
/// catalog, environmental workset, native provider or initialized Host is added.
pub fn prepare_source_definitions<'a>(
    workset: &'a [ExpandedAuthoringPlot],
    selections: &[SourceDefinitionSelection<'a>],
    bounds: SourceDefinitionBounds,
) -> Result<Vec<PreparedSourceDefinition<'a>>, String> {
    if workset.is_empty()
        || workset.len() > bounds.maximum_entries
        || selections.len() != workset.len()
        || bounds.maximum_total_image_bytes == 0
        || bounds.maximum_total_expanded_bytes == 0
    {
        return Err("selected Source definition entry bounds".into());
    }
    // Check the entire ordinal/identity map before image construction.
    for (entry, (source, selected)) in workset.iter().zip(selections).enumerate() {
        if selected.entry != entry
            || selected.expanded_plot_id != &source.expanded.expanded_plot_id
            || workset[..entry]
                .iter()
                .any(|prior| prior.expanded.expanded_plot_id == source.expanded.expanded_plot_id)
        {
            return Err("selected Source definition entry identity/order".into());
        }
    }
    let mut prepared = Vec::new();
    prepared
        .try_reserve_exact(workset.len())
        .map_err(|_| "selected Source definition allocation")?;
    let mut image_bytes = 0usize;
    let mut expanded_bytes = 0usize;
    for (entry, (source, selected)) in workset.iter().zip(selections).enumerate() {
        let mut limits = bounds.software;
        limits.maximum_total_image_bytes = limits.maximum_total_image_bytes.min(
            bounds
                .maximum_total_image_bytes
                .checked_sub(image_bytes)
                .ok_or("selected Source definition image total")?,
        );
        limits.maximum_total_expanded_bytes = limits.maximum_total_expanded_bytes.min(
            bounds
                .maximum_total_expanded_bytes
                .checked_sub(expanded_bytes)
                .ok_or("selected Source definition expanded total")?,
        );
        let software = prepare_selected_software(&source.expanded, selected.software, limits)?;
        for definition in &software {
            image_bytes = image_bytes
                .checked_add(definition.image.len())
                .filter(|n| *n <= bounds.maximum_total_image_bytes)
                .ok_or("selected Source definition image total")?;
            expanded_bytes = expanded_bytes
                .checked_add(definition.expanded_offer_bytes)
                .filter(|n| *n <= bounds.maximum_total_expanded_bytes)
                .ok_or("selected Source definition expanded total")?;
        }
        prepared.push(PreparedSourceDefinition {
            entry,
            source,
            software,
        });
    }
    Ok(prepared)
}
