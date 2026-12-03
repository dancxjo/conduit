//! Application-owned finite preparation; native providers remain with the caller.
//! No advertisement, authority or native readiness is manufactured here.
use super::{software::ReadySoftwareBacks, ApplianceBack as Driver};
use crate::{construction::ApplianceSource, CaptureBack};
use alloc::boxed::Box;
use conduit_core as c;
use conduit_kernel::{self as k, scheduler::FixedScheduler, ValueStorage};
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
    let (lowered, _) = lowering::lower_plan_fragment_from_plan(plan, &fragment.fragment_id)
        .map_err(|_| PreparationRefusal::Plan)?;
    if lowered.nodes.len() != N
        || lowered.node_specs.len() != N
        || lowered.cords.len() != C
        || !lowered.fusions.is_empty()
        || !lowered.fore_ports.is_empty()
        || !lowered.states.is_empty()
        || !lowered.remote_endpoints.is_empty()
        || lowered
            .node_specs
            .iter()
            .any(|n| n.input_cords[P..].iter().any(Option::is_some))
    {
        return Err(PreparationRefusal::Geometry);
    }
    let mut covered = [false; N];
    for placement in &fragment.startup_order {
        let node = lowered
            .identity
            .node_for_placement(placement)
            .ok_or(PreparationRefusal::Geometry)?;
        let slot = covered
            .get_mut(usize::from(node.0))
            .ok_or(PreparationRefusal::Geometry)?;
        if *slot {
            return Err(PreparationRefusal::Geometry);
        }
        *slot = true;
    }
    if covered.contains(&false)
        || fragment
            .placements
            .iter()
            .filter(|p| p.kind_id.as_str() == conduit_pulse_capture::PULSE_READ_KIND)
            .count()
            != 1
    {
        return Err(PreparationRefusal::Geometry);
    }
    let pulse_node = lowered
        .nodes
        .iter()
        .find(|node| {
            fragment.placements.iter().any(|p| {
                p.placement_id == node.placement_id
                    && p.kind_id.as_str() == conduit_pulse_capture::PULSE_READ_KIND
            })
        })
        .ok_or(PreparationRefusal::Geometry)?
        .node;
    let count = cadence.count;
    let period_ms = cadence.period_ms;
    let nodes = core::array::from_fn(|i| {
        let rich = lowered.node_specs[i];
        debug_assert!(rich.input_cords[P..].iter().all(Option::is_none));
        conduit_kernel::scheduler::NodeSpec {
            input_cords: core::array::from_fn(|port| rich.input_cords[port]),
            maximum_step_fuel: rich.maximum_step_fuel,
        }
    });
    let cords = core::array::from_fn(|i| lowered.cords[i].spec);
    let mut routes = k::FixedRoutes::<R, C>::new(P as u16);
    for route in &lowered.routes {
        routes
            .install(
                route.source_node,
                route.source_port,
                route.range,
                &route.targets,
            )
            .map_err(|_| PreparationRefusal::Storage)?;
    }
    routes.seal().map_err(|_| PreparationRefusal::Storage)?;
    let mut calls = k::FixedHostCallBindings::<N>::new(1);
    for call in &lowered.host_calls {
        calls
            .install(call.node, call.binding)
            .map_err(|_| PreparationRefusal::Storage)?;
    }
    calls.seal().map_err(|_| PreparationRefusal::Storage)?;
    let mut values = super::prepare_value_storage().map_err(|_| PreparationRefusal::Storage)?;
    let sign_bytes = lowered.sign_bytes;
    let sign_slots = lowered.sign_items.max(
        u16::try_from(
            (lowered.sign_bytes as usize).div_ceil(core::mem::size_of::<k::KernelEvent>()),
        )
        .map_err(|_| PreparationRefusal::Storage)?,
    );
    let tick_node = lowered
        .nodes
        .iter()
        .find(|node| {
            fragment.placements.iter().any(|gear| {
                gear.placement_id == node.placement_id
                    && gear.kind_id.as_str() == conduit_time::TICK_KIND
            })
        })
        .ok_or(PreparationRefusal::Geometry)?
        .node;
    let (drivers, selectors, values) = {
        let wait = values
            .store(&c::encode_monotonic_duration(period_ms))
            .map_err(|_| PreparationRefusal::Storage)?;
        let mut selectors: [Option<PreparedCanonicalSelector>; N] = core::array::from_fn(|_| None);
        let mut drivers: [Option<Driver>; N] = core::array::from_fn(|_| None);
        for placement in &fragment.startup_order {
            let i = usize::from(
                lowered
                    .identity
                    .node_for_placement(placement)
                    .ok_or(PreparationRefusal::Geometry)?
                    .0,
            );
            let gear = fragment
                .placements
                .iter()
                .find(|g| &g.placement_id == placement)
                .ok_or(PreparationRefusal::Geometry)?;
            drivers[i] = Some(if gear.kind_id.as_str() == conduit_time::TICK_KIND {
                Driver::Tick(
                    conduit_time::TickBack::counted(wait, count)
                        .ok_or(PreparationRefusal::Storage)?,
                )
            } else if gear.kind_id.as_str() == conduit_pulse_capture::PULSE_READ_KIND {
                Driver::Native(CaptureBack::pulse(1024))
            } else {
                let prepared = software
                    .take_selected(fragment, placement)
                    .map_err(|_| PreparationRefusal::Selection)?;
                selectors[i] = prepared.selector;
                prepared.driver
            });
        }
        (
            drivers.map(|driver| driver.expect("preflight covers every node")),
            selectors,
            values,
        )
    };
    let kernel = FixedScheduler::<_, _, _, N, C, P, C, R, C, N, N>::new_boxed_with_active_counts_and_host_calls(
        N, C,
        nodes,
        cords,
        routes,
        calls,
        drivers,
        values,
        k::HostedSignLog::new(sign_slots, sign_bytes).map_err(|_| PreparationRefusal::Storage)?,
    )
    .map_err(|_| PreparationRefusal::Storage)?;
    Ok(PreparedAppliance {
        kernel,
        selectors,
        lowered,
        tick_node,
        pulse_node,
    })
}
