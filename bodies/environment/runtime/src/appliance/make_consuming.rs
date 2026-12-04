//! Consume verified rich material before constructing initialized software/kernel.
use super::super::preparation::ApplicationLayout;
use super::*;
use conduit_semantic_catalog::{prepare_selected_operations, ReadyOperationSelection};

/// Exact verified scope retained after retiring the complete Plan contracts.
pub struct ApplianceScope {
    pub source: c::PlotIdentity,
    pub plan_id: c::PlanId,
    pub fragment_id: c::FragmentId,
    pub host_id: c::HostId,
    pub boot_id: c::BootId,
    pub offer_generation: c::OfferGeneration,
}
/// The caller binds actual native possession while this complete Plan exists.
/// No initialized application software or kernel is retained in this phase.
pub struct StagedMakeAppliance {
    plan: c::Plan,
    // Hold replaced inert identity bytes through native binding. Their holes
    // become reusable only together with the retired Plan, avoiding fragments.
    // These bytes supply no current possession or authority.
    retired_boots: Vec<c::BootId>,
    layout: ApplicationLayout,
    scope: ApplianceScope,
    selections: Vec<ReadyOperationSelection>,
    metadata: Vec<GearMetadata>,
    count: u64,
    period_ms: u64,
}
pub struct ConsumingMakeAppliance {
    layout: ApplicationLayout,
    scope: ApplianceScope,
    selections: Vec<ReadyOperationSelection>,
    metadata: Vec<GearMetadata>,
    count: u64,
    period_ms: u64,
}
pub struct PreparedConsumedAppliance {
    pub prepared: PreparedAppliance,
    pub scope: ApplianceScope,
    pub count: u64,
    pub period_ms: u64,
}
impl ApplianceMakeMaterial {
    /// Build-side immutable placement frames; these are inert selected facts.
    pub fn placements(&self) -> &[c::PlannedGear] {
        &self.plan.fragments[0].placements
    }
    /// # Safety
    /// Same independent complete-firmware authentication requirement as
    /// prepare_for_boot. No native readiness or authority comes from material.
    pub unsafe fn stage_for_boot(
        self,
        boot: c::BootId,
    ) -> Result<StagedMakeAppliance, PreparationRefusal> {
        let mut retired_boots = Vec::with_capacity(preparation::N * 2 + 1);
        let material = self.rebind_boot(boot, &mut retired_boots)?;
        let fragment = &material.plan.fragments[0];
        let placements: Vec<_> = fragment
            .startup_order
            .iter()
            .filter(|id| {
                fragment.placements.iter().any(|g| {
                    &g.placement_id == *id
                        && ![
                            conduit_time::TICK_KIND,
                            conduit_pulse_capture::PULSE_READ_KIND,
                        ]
                        .contains(&g.kind_id.as_str())
                })
            })
            .cloned()
            .collect();
        let selections = prepare_selected_operations(fragment, &placements, preparation::N)
            .map_err(|_| PreparationRefusal::Selection)?;
        let mut layout =
            ApplicationLayout::from_plan(&material.plan, material.count, material.period_ms)?;
        // These application factories prepare storage only, with no steps or
        // native effects. Lowered node identities/execution order stay exact.
        layout.prepare_large_software_first();
        let scope = ApplianceScope {
            source: c::PlotIdentity {
                source_document_id: material.plan.source_document_id.clone(),
                checked_plot_id: material.plan.checked_plot_id.clone(),
                expanded_plot_id: material.plan.expanded_plot_id.clone(),
            },
            plan_id: material.plan.plan_id.clone(),
            fragment_id: fragment.fragment_id.clone(),
            host_id: fragment.host_id.clone(),
            boot_id: fragment.boot_id.clone(),
            offer_generation: fragment.offer_generation,
        };
        Ok(StagedMakeAppliance {
            plan: material.plan,
            retired_boots,
            layout,
            scope,
            selections,
            metadata: material.metadata,
            count: material.count,
            period_ms: material.period_ms,
        })
    }
}
impl StagedMakeAppliance {
    pub fn plan(&self) -> &c::Plan {
        &self.plan
    }
    pub fn layout(&self) -> &ApplicationLayout {
        &self.layout
    }
    pub fn count(&self) -> u64 {
        self.count
    }
    pub fn period_ms(&self) -> u64 {
        self.period_ms
    }
    /// Caller must have independently bound its native owners first. This
    /// retires only inert contracts, never a capability or active native owner.
    pub fn retire_plan(self) -> ConsumingMakeAppliance {
        let Self {
            plan,
            retired_boots,
            layout,
            scope,
            selections,
            metadata,
            count,
            period_ms,
        } = self;
        drop(plan);
        drop(retired_boots);
        ConsumingMakeAppliance {
            layout,
            scope,
            selections,
            metadata,
            count,
            period_ms,
        }
    }
}
impl ConsumingMakeAppliance {
    /// Read one immutable compiled-in placement at a time. The opaque catalog
    /// selection binds every decoded/rebound fact before operation transfer.
    /// A late refusal is terminal; earlier transferred software is dropped.
    pub fn prepare(
        self,
        read: impl FnMut(&c::PlacementId) -> Result<c::PlannedGear, PreparationRefusal>,
    ) -> Result<PreparedConsumedAppliance, PreparationRefusal> {
        let Self {
            layout,
            scope,
            selections,
            metadata,
            count,
            period_ms,
        } = self;
        let mut software = super::super::software::ReadySoftwareBacks::stream_selection(
            &scope, &metadata, selections, count, read,
        )?;
        let prepared = layout.build(&mut software)?;
        drop(software);
        Ok(PreparedConsumedAppliance {
            prepared,
            scope,
            count,
            period_ms,
        })
    }
}
