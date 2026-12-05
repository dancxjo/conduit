//! One canonical fragment encoder, with bounded incremental placement input.
use super::*;
mod parts;
mod placement;
mod tail;
pub use parts::{FragmentFingerprintHeader, FragmentFingerprintTail};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FragmentFingerprintRefusal {
    PlacementCountOverflow,
    UnexpectedPlacement,
    IncompletePlacements,
}

/// Canonical encoding only: no selection, sorting, semantic admission or effect
/// authority. Supply records in the exact canonical order selected by planning.
/// Header/placement input is borrowed only for each call, so an admitted
/// preparation path can retire each materialized placement immediately afterward.
/// A refused extra record poisons finalization; partial input has no fingerprint.
pub struct FragmentFingerprintBuilder {
    canonical: CanonicalHash,
    remaining: usize,
    refusal: Option<FragmentFingerprintRefusal>,
}
impl FragmentFingerprintBuilder {
    pub fn new(header: FragmentFingerprintHeader<'_>, placements: usize) -> Self {
        let mut canonical = CanonicalHash::new();
        push_header(&mut canonical, header);
        let count = u32::try_from(placements);
        if let Ok(count) = count {
            push_u32(&mut canonical, count);
        }
        Self {
            canonical,
            remaining: placements,
            refusal: count
                .err()
                .map(|_| FragmentFingerprintRefusal::PlacementCountOverflow),
        }
    }
    pub fn push_placement(
        &mut self,
        gear: &crate::PlannedGear,
    ) -> Result<(), FragmentFingerprintRefusal> {
        if let Some(refusal) = self.refusal {
            return Err(refusal);
        }
        if self.remaining == 0 {
            self.refusal = Some(FragmentFingerprintRefusal::UnexpectedPlacement);
            return Err(FragmentFingerprintRefusal::UnexpectedPlacement);
        }
        placement::push_placement(&mut self.canonical, gear);
        self.remaining -= 1;
        Ok(())
    }
    pub fn finish(
        self,
        tail: FragmentFingerprintTail<'_>,
    ) -> Result<FragmentId, FragmentFingerprintRefusal> {
        if let Some(refusal) = self.refusal {
            return Err(refusal);
        }
        if self.remaining != 0 {
            return Err(FragmentFingerprintRefusal::IncompletePlacements);
        }
        let mut canonical = self.canonical;
        tail::push_tail(&mut canonical, tail);
        Ok(FragmentId::from(crate::hex_digest(&canonical.finish())))
    }
}
pub fn compute_fragment_id(fragment: &PlanFragment) -> FragmentId {
    let mut builder = FragmentFingerprintBuilder::new(fragment.into(), fragment.placements.len());
    for gear in &fragment.placements {
        builder
            .push_placement(gear)
            .expect("count borrowed from this same immutable fragment");
    }
    builder
        .finish(fragment.into())
        .expect("complete placement sequence")
}
fn push_header(canonical: &mut impl CanonicalSink, header: FragmentFingerprintHeader<'_>) {
    push_string(canonical, header.source_document_id.as_str());
    push_string(canonical, header.checked_plot_id.as_str());
    push_string(canonical, header.expanded_plot_id.as_str());
    canonical.push(header.completion_policy as u8);
    if !header.realization_backs.is_empty() {
        plan_realization::push_canonical(canonical, header.realization_backs);
    }
    push_string(canonical, header.host_id.as_str());
    push_string(canonical, header.boot_id.as_str());
    push_u64(canonical, header.offer_generation.0);
    execution_regions::push_canonical(canonical, header.execution_regions);
    execution_fusion::push_canonical(canonical, header.execution_fusions);
}

/// Digest exactly the existing canonical placement encoding. This inspects no
/// authority and does not establish that the gear belongs to a valid Plan.
pub fn planned_gear_digest(gear: &crate::PlannedGear) -> [u8; 32] {
    let mut canonical = CanonicalHash::new();
    placement::push_placement(&mut canonical, gear);
    canonical.finish()
}

/// Encode the same placement with an independently retained semantic contract.
/// This is pure canonical encoding, not proof of selection or authority.
pub fn planned_gear_digest_with_contract(
    gear: &crate::PlannedGear,
    contract: &crate::KindSemanticContract,
) -> [u8; 32] {
    let mut canonical = CanonicalHash::new();
    placement::push_placement_with_contract(&mut canonical, gear, contract);
    canonical.finish()
}

/// Same canonical placement encoding with separately owned operation facts.
/// Encoding does not grant selection, initialization or native authority.
pub fn planned_gear_digest_with_operation(
    gear: &crate::PlannedGear,
    configuration: &[crate::ConfigurationEntry],
    contract: &crate::KindSemanticContract,
) -> [u8; 32] {
    let mut canonical = CanonicalHash::new();
    placement::push_placement_with_operation(&mut canonical, gear, configuration, contract);
    canonical.finish()
}
