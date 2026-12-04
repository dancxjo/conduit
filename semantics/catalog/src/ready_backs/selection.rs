//! Opaque borrowed-Plan preparation evidence, never initialized or native authority.
use super::*;
use alloc::rc::Rc;
struct Scope {
    source: c::SourceDocumentId,
    checked: c::CheckedPlotId,
    expanded: c::ExpandedPlotId,
    plan: c::PlanId,
    fragment: c::FragmentId,
    host: c::HostId,
    boot: c::BootId,
    generation: c::OfferGeneration,
}
/// Not Clone or Deserialize: consumption checks the actual retained owner and
/// pinned gear again before transferring its one initialized operation.
pub struct ReadyOperationSelection {
    scope: Rc<Scope>,
    placement: c::PlacementId,
    digest: [u8; 32],
    compact_digest: [u8; 32],
}
impl ReadyOperationSelection {
    pub fn placement_id(&self) -> &c::PlacementId {
        &self.placement
    }
    pub fn plan_id(&self) -> &c::PlanId {
        &self.scope.plan
    }
    pub fn fragment_id(&self) -> &c::FragmentId {
        &self.scope.fragment
    }
    pub fn host_id(&self) -> &c::HostId {
        &self.scope.host
    }
    pub fn boot_id(&self) -> &c::BootId {
        &self.scope.boot
    }
}
/// Verify the complete fragment and selection map before allocating receipts.
/// Caller separately admits this allocating preparation and native realization.
pub fn prepare_selected_operations(
    fragment: &c::PlanFragment,
    placements: &[c::PlacementId],
    maximum: usize,
) -> Result<Vec<ReadyOperationSelection>, SoftwareRefusal> {
    if placements.len() > maximum || !c::verify_plan_fragment(fragment) {
        return Err(SoftwareRefusal::Selection);
    }
    for (i, placement) in placements.iter().enumerate() {
        if placements[..i].contains(placement)
            || fragment
                .placements
                .iter()
                .filter(|gear| &gear.placement_id == placement)
                .count()
                != 1
        {
            return Err(SoftwareRefusal::Selection);
        }
    }
    let mut result = Vec::new();
    result
        .try_reserve_exact(placements.len())
        .map_err(|_| SoftwareRefusal::Initialization)?;
    if placements.is_empty() {
        return Ok(result);
    }
    let scope = Rc::new(Scope {
        source: fragment.source_document_id.clone(),
        checked: fragment.checked_plot_id.clone(),
        expanded: fragment.expanded_plot_id.clone(),
        plan: fragment.plan_id.clone(),
        fragment: fragment.fragment_id.clone(),
        host: fragment.host_id.clone(),
        boot: fragment.boot_id.clone(),
        generation: fragment.offer_generation,
    });
    for placement in placements {
        let gear = fragment
            .placements
            .iter()
            .find(|gear| &gear.placement_id == placement)
            .ok_or(SoftwareRefusal::Selection)?;
        result.push(ReadyOperationSelection {
            scope: Rc::clone(&scope),
            placement: placement.clone(),
            digest: c::planned_gear_digest(gear),
            compact_digest: c::planned_gear_digest_with_contract(
                gear,
                &c::KindSemanticContract {
                    configuration: Vec::new(),
                    laws: Vec::new(),
                },
            ),
        });
    }
    Ok(result)
}
/// Compact pinned placement. Its retired semantic contract is never exposed as
/// a complete PlannedGear; actual factory output must reconstruct its digest.
pub struct PreparedOperationSelection {
    selection: ReadyOperationSelection,
    gear: c::PlannedGear,
    configuration_detached: bool,
}
pub struct PreparedOperationFacts<'a> {
    pub gear: &'a c::GearId,
    pub kind: &'a c::KindId,
    pub revision: &'a c::KindIdentity,
    pub configuration: &'a [c::ConfigurationEntry],
    pub inputs: &'a [c::PortDescriptor],
    pub outputs: &'a [c::PortDescriptor],
}
impl PreparedOperationSelection {
    /// Move configuration once into the actual initialized operation. The
    /// original digest remains the final check on those exact produced bytes.
    pub fn take_configuration(&mut self) -> Result<Vec<c::ConfigurationEntry>, SoftwareRefusal> {
        if self.configuration_detached {
            return Err(SoftwareRefusal::AlreadySelected);
        }
        self.configuration_detached = true;
        Ok(core::mem::take(&mut self.gear.configuration))
    }
    pub fn facts(&self) -> PreparedOperationFacts<'_> {
        PreparedOperationFacts {
            gear: &self.gear.gear_id,
            kind: &self.gear.kind_id,
            revision: &self.gear.kind_contract_revision,
            configuration: &self.gear.configuration,
            inputs: &self.gear.inputs,
            outputs: &self.gear.outputs,
        }
    }
}
impl ReadyOperationSelection {
    /// Accept an immutable Make frame that deliberately omits the duplicate
    /// expected contract. Every remaining canonical field is pinned separately;
    /// the original complete pin still checks the initialized factory's contract.
    /// This authenticates no artifact and grants no execution/native authority.
    pub fn prepare_compact_gear(
        self,
        gear: c::PlannedGear,
    ) -> Result<PreparedOperationSelection, SoftwareRefusal> {
        if !gear.semantic_contract.configuration.is_empty()
            || !gear.semantic_contract.laws.is_empty()
            || gear.placement_id != self.placement
            || gear.host_id != self.scope.host
            || gear.boot_id != self.scope.boot
            || gear.offer_generation != self.scope.generation
            || c::planned_gear_digest(&gear) != self.compact_digest
        {
            return Err(SoftwareRefusal::Selection);
        }
        Ok(PreparedOperationSelection {
            selection: self,
            gear,
            configuration_detached: false,
        })
    }
}
impl<T> ReadyBacks<T> {
    /// The actual initialized offer supplies the retired semantic bytes. Digest
    /// equality restores their exact original pin, then all ordinary selection
    /// checks and one-time ownership transfer still apply.
    pub fn take_prepared_facts(
        &mut self,
        prepared: PreparedOperationSelection,
    ) -> Result<T, SoftwareRefusal> {
        let selection = &prepared.selection;
        let scope = &selection.scope;
        let gear = &prepared.gear;
        if scope.source != self.source
            || scope.checked != self.checked
            || scope.expanded != self.expanded
            || scope.host != self.host
            || scope.boot != self.boot
            || self.generation != Some(scope.generation)
            || gear.placement_id != selection.placement
            || gear.offer_generation != scope.generation
        {
            return Err(SoftwareRefusal::Selection);
        }
        let operation = self
            .operations
            .iter()
            .find(|op| op.gear == gear.gear_id)
            .ok_or(SoftwareRefusal::Selection)?;
        let configuration = if prepared.configuration_detached {
            operation.configuration.as_slice()
        } else {
            gear.configuration.as_slice()
        };
        if c::planned_gear_digest_with_operation(
            gear,
            configuration,
            &operation.offer.semantic_contract,
        ) != selection.digest
        {
            return Err(SoftwareRefusal::Selection);
        }
        let index = self.selected_gear_index_with_facts(
            gear,
            configuration,
            &operation.offer.semantic_contract,
        )?;
        self.operations[index]
            .prepared
            .take()
            .ok_or(SoftwareRefusal::AlreadySelected)
    }
}
