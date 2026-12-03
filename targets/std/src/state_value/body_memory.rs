//! Preparation owners of the qualified fresh Body State initialization path.
use super::*;
use core::mem::size_of;

pub(crate) fn preparation_backing_bound(
    fragment: &conduit_core::PlanFragment,
    state: &conduit_core::PlannedStateBoundary,
    body: &str,
    root_bytes: usize,
) -> Option<usize> {
    let placement = fragment
        .placements
        .iter()
        .find(|p| p.gear_id == state.gear_id)?;
    let configured = placement.configuration.iter().find_map(|entry| {
        if entry.key == "initial" {
            if let conduit_core::ConfigurationValue::Structured(value) = &entry.value {
                return Some(value);
            }
        }
        None
    })?;
    let encoded = configured.canonical_value();
    let layout = StructuredInfoValue::state_initialization_layout(encoded)?;
    let binding = body
        .len()
        .checked_add(state.state_id.as_str().len())?
        .checked_add(state.value_kind.0.len())?;
    let plot = fragment
        .source_document_id
        .0
        .len()
        .checked_add(fragment.checked_plot_id.0.len())?
        .checked_add(fragment.expanded_plot_id.0.len())?;
    let play = fragment
        .plan_id
        .0
        .len()
        .checked_add(fragment.host_id.0.len())?
        .checked_add(fragment.boot_id.0.len())?
        .checked_add(64)?;
    // Local partition Play, expected Play verification, and the temporary
    // continuity binding's cloned Play have independent named ownership.
    let continuity = size_of::<continuity::StateExecutionBinding>()
        .checked_add(plot)?
        .checked_add(play.checked_mul(3)?)?
        .checked_add(state.state_id.as_str().len())?
        .checked_add(state.value_kind.0.len())?
        .checked_add(state.initial_value.as_ref().map_or(0, Vec::len))?;
    let back = size_of::<InstalledDurableStateBack>()
        .checked_add(binding)?
        .checked_add(layout.validator_retained_bytes)?;
    let file = InstalledDurableStateHost::preparation_backing_bound(
        root_bytes.max("/proc/self/fd/".len() + 20),
        binding,
        state.maximum_value_bytes as usize,
    )?;
    // The initialized owner retains the exact Source/contract witness;
    // this funded path compares it without reconstructing a semantic Kind.
    continuity
        .checked_add(back)?
        .checked_add(file)?
        .checked_add(layout.preparation_peak_bytes)?
        .checked_add(size_of::<StructuredInfoValue>())?
        .checked_add(size_of::<PreparedStructuredValueValidator>())
}
