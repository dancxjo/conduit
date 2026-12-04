//! Trusted firmware material for this application's existing finite appliance.
//! This is not a general executable ABI or an authenticated received document.
use super::{
    preparation::{self, PreparationRefusal, PreparedAppliance},
    software::ReadySoftwareBacks,
};
use crate::construction::ApplianceSource;
use alloc::vec::Vec;
use conduit_core as c;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct GearMetadata {
    pub(crate) gear: c::GearId,
    pub(crate) startup_parameters: Vec<c::FrontStartupParameter>,
    pub(crate) shorthand: Option<(c::PortId, c::PortId)>,
}
/// Fields are private: only checked build material may create a witness.
/// Deserialization is inert and does not authenticate origin or grant authority.
#[derive(Serialize, Deserialize)]
pub struct ApplianceMakeMaterial {
    plan: c::Plan,
    metadata: Vec<GearMetadata>,
    count: u64,
    period_ms: u64,
}
pub struct PreparedMakeAppliance {
    pub prepared: PreparedAppliance,
    pub plan: c::Plan,
    pub count: u64,
    pub period_ms: u64,
}
impl ApplianceMakeMaterial {
    /// Build-side only: bind the ordinary planner's template to checked Source.
    pub fn from_checked(
        source: &ApplianceSource,
        plan: c::Plan,
    ) -> Result<Self, PreparationRefusal> {
        let cadence = source
            .checked_cadence()
            .map_err(|_| PreparationRefusal::Source)?;
        if !c::verify_plan(&plan)
            || plan.fragments.len() != 1
            || plan.source_document_id != source.expanded.source_document_id
            || plan.checked_plot_id != source.expanded.checked_plot_id
            || plan.expanded_plot_id != source.expanded.expanded_plot_id
            || source
                .expanded
                .gears
                .iter()
                .any(|g| !g.resource_ports.is_empty())
        {
            return Err(PreparationRefusal::Source);
        }
        // The same preparation validation checks every Source gear and Cord.
        let fragment = &plan.fragments[0];
        let mut software =
            ReadySoftwareBacks::prepare(source, fragment.host_id.clone(), fragment.boot_id.clone())
                .map_err(|_| PreparationRefusal::Selection)?;
        software
            .current_offers(
                &fragment.host_id,
                &fragment.boot_id,
                fragment.offer_generation,
            )
            .map_err(|_| PreparationRefusal::Selection)?;
        let prepared = preparation::prepare(source, &plan, &mut software)?;
        drop(prepared);
        Ok(Self {
            plan,
            count: cadence.count,
            period_ms: cadence.period_ms,
            metadata: source
                .expanded
                .gears
                .iter()
                .map(|g| GearMetadata {
                    gear: g.gear_id.clone(),
                    startup_parameters: g.startup_parameters.clone(),
                    shorthand: g.shorthand.clone(),
                })
                .collect(),
        })
    }
    /// # Safety
    /// Root must authenticate these complete bytes as part of its independently
    /// trusted firmware artifact. Decoding, embedded identities or a digest from
    /// the same document are not evidence of origin. The template contains no
    /// live native possession. Caller must separately bind capture and waits.
    /// Only Boot is rebound; the application-selected Host and all Source,
    /// configuration, topology and implementation facts remain unchanged.
    pub unsafe fn prepare_for_boot(
        self,
        boot: c::BootId,
    ) -> Result<PreparedMakeAppliance, PreparationRefusal> {
        let mut retired_boots = Vec::with_capacity(preparation::N * 2 + 1);
        let material = self.rebind_boot(boot, &mut retired_boots)?;
        let mut software = ReadySoftwareBacks::make_selection(&material.metadata, material.count)?;
        let prepared = preparation::prepare_with_selection(
            &material.plan,
            &mut software,
            material.count,
            material.period_ms,
        )?;
        Ok(PreparedMakeAppliance {
            prepared,
            plan: material.plan,
            count: material.count,
            period_ms: material.period_ms,
        })
    }
    fn rebind_boot(
        mut self,
        boot: c::BootId,
        retired_boots: &mut Vec<c::BootId>,
    ) -> Result<Self, PreparationRefusal> {
        if boot.as_str().is_empty()
            || !c::verify_plan(&self.plan)
            || !self.plan.activations.is_empty()
            || !self.plan.activation_preparations.is_empty()
            || self.plan.fragments.len() != 1
            || self.metadata.len() != preparation::N
            || self.count == 0
            || self.plan.fragments[0].placements.len() != preparation::N
        {
            return Err(PreparationRefusal::Source);
        }
        let fragment = &mut self.plan.fragments[0];
        for (i, facts) in self.metadata.iter().enumerate() {
            if self.metadata[..i].iter().any(|m| m.gear == facts.gear)
                || fragment
                    .placements
                    .iter()
                    .filter(|p| p.gear_id == facts.gear)
                    .count()
                    != 1
            {
                return Err(PreparationRefusal::Source);
            }
        }
        let mut ticks = fragment
            .placements
            .iter()
            .filter(|p| p.kind_id.as_str() == conduit_time::TICK_KIND);
        let tick = ticks.next().ok_or(PreparationRefusal::Source)?;
        let cadence = conduit_time::parse_tick_configuration(&tick.configuration)
            .map_err(|_| PreparationRefusal::Source)?;
        if ticks.next().is_some()
            || cadence.count != self.count
            || cadence.period_ms != self.period_ms
        {
            return Err(PreparationRefusal::Source);
        }
        retired_boots.push(core::mem::replace(&mut fragment.boot_id, boot.clone()));
        for gear in &mut fragment.placements {
            retired_boots.push(core::mem::replace(&mut gear.boot_id, boot.clone()));
            for authority in &mut gear.authority {
                retired_boots.push(core::mem::replace(&mut authority.boot_id, boot.clone()));
            }
        }
        let fragment = self.plan.fragments.remove(0);
        self.plan = c::seal_plan_with_realization_backs_and_completion(
            c::PlotIdentity {
                source_document_id: self.plan.source_document_id,
                checked_plot_id: self.plan.checked_plot_id,
                expanded_plot_id: self.plan.expanded_plot_id,
            },
            self.plan.completion_policy,
            self.plan.realization_backs,
            alloc::vec![fragment],
        );
        Ok(self)
    }
}

#[path = "make_consuming.rs"]
mod consuming;
pub use consuming::{
    ApplianceScope, ConsumingMakeAppliance, PreparedConsumedAppliance, StagedMakeAppliance,
};
