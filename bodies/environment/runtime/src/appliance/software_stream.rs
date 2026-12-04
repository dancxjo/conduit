//! One-placement checked initialization after complete Plan retirement.
use super::super::{
    make_material::{ApplianceScope, GearMetadata},
    preparation::{LayoutSelection, PreparationRefusal},
};
use super::*;
use conduit_semantic_catalog::ReadyOperationSelection;

impl ReadySoftwareBacks {
    pub(in crate::appliance) fn stream_selection<'a>(
        scope: &'a ApplianceScope,
        metadata: &'a [GearMetadata],
        selections: Vec<ReadyOperationSelection>,
        count: u64,
        read: impl FnMut(&c::PlacementId) -> Result<c::PlannedGear, PreparationRefusal> + 'a,
    ) -> Result<impl LayoutSelection + 'a, PreparationRefusal> {
        Ok(StreamSelection {
            scope,
            metadata,
            selections,
            count: u32::try_from(count).map_err(|_| PreparationRefusal::Source)?,
            sequence: PublicationSequence::prepare(count),
            read,
        })
    }
}
struct StreamSelection<'a, F> {
    scope: &'a ApplianceScope,
    metadata: &'a [GearMetadata],
    selections: Vec<ReadyOperationSelection>,
    count: u32,
    sequence: PublicationSequence,
    read: F,
}
impl<F: FnMut(&c::PlacementId) -> Result<c::PlannedGear, PreparationRefusal>> LayoutSelection
    for StreamSelection<'_, F>
{
    fn take(
        &mut self,
        placement: &c::PlacementId,
    ) -> Result<PreparedSoftwareOperation, PreparationRefusal> {
        let index = self
            .selections
            .iter()
            .position(|s| s.placement_id() == placement)
            .ok_or(PreparationRefusal::Selection)?;
        let selection = self.selections.remove(index);
        if selection.plan_id() != &self.scope.plan_id
            || selection.fragment_id() != &self.scope.fragment_id
            || selection.host_id() != &self.scope.host_id
            || selection.boot_id() != &self.scope.boot_id
        {
            return Err(PreparationRefusal::Selection);
        }
        let mut selected = (self.read)(placement)?;
        // Exact same Boot-only rebinding as the original complete material.
        // Canonical token validation below checks every other placement fact.
        selected.boot_id = self.scope.boot_id.clone();
        for authority in &mut selected.authority {
            authority.boot_id = self.scope.boot_id.clone();
        }
        // Make omits only the duplicate expected semantic contract. Catalog
        // validates every remaining canonical field before factory allocation;
        // transfer checks the original full pin using the actual offer contract.
        let mut selected = selection
            .prepare_compact_gear(selected)
            .map_err(|_| PreparationRefusal::Selection)?;
        let facts = selected.facts();
        let metadata = self
            .metadata
            .iter()
            .find(|m| &m.gear == facts.gear)
            .ok_or(PreparationRefusal::Source)?;
        let initialized =
            initialize_parts(facts.kind, facts.configuration, self.count, &self.sequence)
                .map_err(|_| PreparationRefusal::Selection)?;
        let operation = ready_pinned_operation(
            &mut selected,
            &metadata.startup_parameters,
            &metadata.shorthand,
            initialized,
        )
        .map_err(|_| PreparationRefusal::Selection)?;
        let mut owner = conduit_semantic_catalog::ReadyBacks::new(
            c::PlotIdentity {
                source_document_id: self.scope.source.source_document_id.clone(),
                checked_plot_id: self.scope.source.checked_plot_id.clone(),
                expanded_plot_id: self.scope.source.expanded_plot_id.clone(),
            },
            self.scope.host_id.clone(),
            self.scope.boot_id.clone(),
            vec![operation],
        );
        owner
            .current_offers(
                &self.scope.host_id,
                &self.scope.boot_id,
                self.scope.offer_generation,
            )
            .map_err(|_| PreparationRefusal::Selection)?;
        let prepared = owner
            .take_prepared_facts(selected)
            .map_err(|_| PreparationRefusal::Selection)?;
        owner
            .release_transferred_metadata()
            .map_err(|_| PreparationRefusal::Selection)?;
        Ok(prepared)
    }
    fn finish(&mut self) -> Result<(), PreparationRefusal> {
        if !self.selections.is_empty() {
            return Err(PreparationRefusal::Selection);
        }
        Ok(())
    }
}
