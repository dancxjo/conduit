//! Application-owned finite preparation; native providers remain with the caller.
//! No advertisement, authority or native readiness is manufactured here.
use super::{software::ReadySoftwareBacks, ApplianceBack as Driver};
use crate::construction::ApplianceSource;
use alloc::boxed::Box;
use conduit_core as c;
use conduit_kernel::{self as k, scheduler::FixedScheduler};
use conduit_plan_lowering::lowering::{self, LoweredPlanFragment};
use conduit_semantic_catalog::PreparedCanonicalSelector;
pub const N: usize = 15;
pub const C: usize = 14;
pub const P: usize = lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE;
const R: usize = N * P;
pub type ApplianceKernel =
    FixedScheduler<Driver, k::HostedValueStore, k::HostedSignLog, N, C, P, C, R, C, N, N>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreparationRefusal {
    Source,
    Plan,
    Geometry,
    Selection,
    Storage,
}
pub struct PreparedAppliance {
    pub kernel: Box<ApplianceKernel>,
    pub selectors: [Option<PreparedCanonicalSelector>; N],
    pub lowered: LoweredPlanFragment,
    pub tick_node: k::NodeId,
    pub pulse_node: k::NodeId,
}
/// Checks the complete local Plan and every software selection before transfer.
/// Native capture/wait ownership and Host Call dispatch stay in the caller.
/// Failure after transfer is terminal: this function does not roll back consumed
/// software when later kernel construction refuses. It creates no memory grant.
pub fn prepare(
    source: &ApplianceSource,
    plan: &c::Plan,
    software: &mut ReadySoftwareBacks,
) -> Result<PreparedAppliance, PreparationRefusal> {
    let cadence = source
        .checked_cadence()
        .map_err(|_| PreparationRefusal::Source)?;
    if !c::verify_plan(plan)
        || plan.fragments.len() != 1
        || !plan.activations.is_empty()
        || plan.source_document_id != source.expanded.source_document_id
        || plan.checked_plot_id != source.expanded.checked_plot_id
        || plan.expanded_plot_id != source.expanded.expanded_plot_id
    {
        return Err(PreparationRefusal::Plan);
    }
    let fragment = &plan.fragments[0];
    if fragment.placements.len() != source.expanded.gears.len() || fragment.startup_order.len() != N
    {
        return Err(PreparationRefusal::Geometry);
    }
    for gear in &source.expanded.gears {
        let selected = fragment
            .placements
            .iter()
            .find(|p| p.gear_id == gear.gear_id)
            .ok_or(PreparationRefusal::Plan)?;
        if selected.kind_id != gear.kind_id
            || selected.kind_contract_revision != gear.kind_contract_revision
            || selected.semantic_contract != gear.semantic_contract
            || selected.terminal_transductions != gear.terminal_transductions
            || selected.pool_references != gear.pool_references
            || selected.configuration != gear.configuration
            || selected.inputs != gear.inputs
            || selected.outputs != gear.outputs
        {
            return Err(PreparationRefusal::Plan);
        }
        if ![
            conduit_time::TICK_KIND,
            conduit_pulse_capture::PULSE_READ_KIND,
        ]
        .contains(&selected.kind_id.as_str())
        {
            software
                .check_selected(fragment, &selected.placement_id)
                .map_err(|_| PreparationRefusal::Selection)?;
        }
    }
    if fragment.connections.len() != source.expanded.connections.len()
        || !fragment.shared_pools.is_empty()
        || !source.expanded.shared_pools.is_empty()
    {
        return Err(PreparationRefusal::Geometry);
    }
    for cord in &source.expanded.connections {
        let source_placement = fragment
            .placements
            .iter()
            .find(|p| p.gear_id == cord.source_gear_id)
            .ok_or(PreparationRefusal::Plan)?;
        let sink_placement = fragment
            .placements
            .iter()
            .find(|p| p.gear_id == cord.sink_gear_id)
            .ok_or(PreparationRefusal::Plan)?;
        if fragment
            .connections
            .iter()
            .filter(|c| {
                c.source_placement_id == source_placement.placement_id
                    && c.source_port_id == cord.source_port_id
                    && c.sink_placement_id == sink_placement.placement_id
                    && c.sink_port_id == cord.sink_port_id
                    && c.value_kind == cord.value_kind
                    && c.track == cord.track
                    && c.temporal == cord.temporal
                    && c.resource.is_none()
                    && c.selected_line.is_none()
                    && c.admitted_lines.is_empty()
            })
            .count()
            != 1
        {
            return Err(PreparationRefusal::Plan);
        }
    }
    prepare_selected(plan, software, cadence.count, cadence.period_ms)
}

pub(super) trait SoftwareSelection {
    fn preflight(&mut self, plan: &c::Plan) -> Result<(), PreparationRefusal>;
    fn take(
        &mut self,
        plan: &c::Plan,
        placement: &c::PlacementId,
    ) -> Result<super::software::PreparedSoftwareOperation, PreparationRefusal>;
    fn finish(&mut self) -> Result<(), PreparationRefusal>;
}
impl SoftwareSelection for ReadySoftwareBacks {
    fn preflight(&mut self, plan: &c::Plan) -> Result<(), PreparationRefusal> {
        let fragment = &plan.fragments[0];
        for gear in &fragment.placements {
            if ![
                conduit_time::TICK_KIND,
                conduit_pulse_capture::PULSE_READ_KIND,
            ]
            .contains(&gear.kind_id.as_str())
            {
                self.check_selected(fragment, &gear.placement_id)
                    .map_err(|_| PreparationRefusal::Selection)?;
            }
        }
        Ok(())
    }
    fn take(
        &mut self,
        plan: &c::Plan,
        placement: &c::PlacementId,
    ) -> Result<super::software::PreparedSoftwareOperation, PreparationRefusal> {
        self.take_selected(&plan.fragments[0], placement)
            .map_err(|_| PreparationRefusal::Selection)
    }
    fn finish(&mut self) -> Result<(), PreparationRefusal> {
        self.release_transferred_metadata()
            .map_err(|_| PreparationRefusal::Selection)
    }
}
pub(super) fn prepare_selected(
    plan: &c::Plan,
    software: &mut ReadySoftwareBacks,
    count: u64,
    period_ms: u64,
) -> Result<PreparedAppliance, PreparationRefusal> {
    prepare_with_selection(plan, software, count, period_ms)
}
pub(super) fn prepare_with_selection(
    plan: &c::Plan,
    software: &mut impl SoftwareSelection,
    count: u64,
    period_ms: u64,
) -> Result<PreparedAppliance, PreparationRefusal> {
    let layout = ApplicationLayout::from_plan(plan, count, period_ms)?;
    software.preflight(plan)?;
    layout.build(&mut BoundSelection { plan, software })
}
struct BoundSelection<'a, S> {
    plan: &'a c::Plan,
    software: &'a mut S,
}
impl<S: SoftwareSelection> LayoutSelection for BoundSelection<'_, S> {
    fn take(
        &mut self,
        placement: &c::PlacementId,
    ) -> Result<super::software::PreparedSoftwareOperation, PreparationRefusal> {
        self.software.take(self.plan, placement)
    }
    fn finish(&mut self) -> Result<(), PreparationRefusal> {
        self.software.finish()
    }
}
#[path = "preparation_layout.rs"]
mod layout;
pub use layout::ApplicationLayout;
pub(super) use layout::LayoutSelection;
