//! Finite two-pass initialization: never retain the complete offer collection.
use super::super::{
    make_material::GearMetadata,
    preparation::{PreparationRefusal, SoftwareSelection, N},
};
use super::*;

impl ReadySoftwareBacks {
    pub(in crate::appliance) fn make_selection<'a>(
        metadata: &'a [GearMetadata],
        count: u64,
    ) -> Result<impl SoftwareSelection + 'a, PreparationRefusal> {
        MakeSelection::new(metadata, count)
    }
}
pub(super) struct MakeSelection<'a> {
    metadata: &'a [GearMetadata],
    count: u32,
    // All actual publication owners share one sequence, exactly as in the
    // batch Source entrance. Preflight preparation cannot commit this sequence.
    sequence: PublicationSequence,
    transferred: [bool; N],
}
impl<'a> MakeSelection<'a> {
    pub(super) fn new(
        metadata: &'a [GearMetadata],
        count: u64,
    ) -> Result<Self, PreparationRefusal> {
        Ok(Self {
            metadata,
            count: u32::try_from(count).map_err(|_| PreparationRefusal::Source)?,
            sequence: PublicationSequence::prepare(count),
            transferred: [false; N],
        })
    }
    fn single(
        &self,
        plan: &c::Plan,
        selected: &c::PlannedGear,
    ) -> Result<ReadySoftwareBacks, SoftwareRefusal> {
        let fragment = &plan.fragments[0];
        let facts = self
            .metadata
            .iter()
            .find(|m| m.gear == selected.gear_id)
            .ok_or(SoftwareRefusal::Source)?;
        let operation = ready_operation_facts(
            OperationFacts {
                gear: &selected.gear_id,
                kind: &selected.kind_id,
                revision: &selected.kind_contract_revision,
                startup_parameters: &facts.startup_parameters,
                shorthand: &facts.shorthand,
                inputs: &selected.inputs,
                outputs: &selected.outputs,
                semantic_contract: &selected.semantic_contract,
                configuration: &selected.configuration,
            },
            initialize_parts(
                &selected.kind_id,
                &selected.configuration,
                self.count,
                &self.sequence,
            )?,
        )?;
        let mut owner = ReadySoftwareBacks {
            inner: conduit_semantic_catalog::ReadyBacks::new(
                c::PlotIdentity {
                    source_document_id: plan.source_document_id.clone(),
                    checked_plot_id: plan.checked_plot_id.clone(),
                    expanded_plot_id: plan.expanded_plot_id.clone(),
                },
                fragment.host_id.clone(),
                fragment.boot_id.clone(),
                vec![operation],
            ),
        };
        owner.current_offers(
            &fragment.host_id,
            &fragment.boot_id,
            fragment.offer_generation,
        )?;
        owner.check_selected(fragment, &selected.placement_id)?;
        Ok(owner)
    }
}
impl SoftwareSelection for MakeSelection<'_> {
    fn preflight(&mut self, plan: &c::Plan) -> Result<(), PreparationRefusal> {
        for (index, selected) in plan.fragments[0].placements.iter().enumerate() {
            if [
                conduit_time::TICK_KIND,
                conduit_pulse_capture::PULSE_READ_KIND,
            ]
            .contains(&selected.kind_id.as_str())
            {
                // Native slots are outside this software transfer collection.
                self.transferred[index] = true;
            } else {
                // Check every actual application initialization/selection before
                // transferring any owner. No native effect or sequence commit.
                drop(
                    self.single(plan, selected)
                        .map_err(|_| PreparationRefusal::Selection)?,
                );
            }
        }
        Ok(())
    }
    fn take(
        &mut self,
        plan: &c::Plan,
        placement: &c::PlacementId,
    ) -> Result<PreparedSoftwareOperation, PreparationRefusal> {
        let fragment = &plan.fragments[0];
        let index = fragment
            .placements
            .iter()
            .position(|g| &g.placement_id == placement)
            .ok_or(PreparationRefusal::Selection)?;
        if self.transferred[index] {
            return Err(PreparationRefusal::Selection);
        }
        let mut owner = self
            .single(plan, &fragment.placements[index])
            .map_err(|_| PreparationRefusal::Selection)?;
        let operation = owner
            .take_selected(fragment, placement)
            .map_err(|_| PreparationRefusal::Selection)?;
        owner
            .release_transferred_metadata()
            .map_err(|_| PreparationRefusal::Selection)?;
        self.transferred[index] = true;
        Ok(operation)
    }
    fn finish(&mut self) -> Result<(), PreparationRefusal> {
        if self.transferred.contains(&false) {
            return Err(PreparationRefusal::Selection);
        }
        Ok(())
    }
}
