//! Exact structural admission separated from software initialization and storage.
use super::*;
use crate::CaptureBack;
use alloc::vec::Vec;
use conduit_kernel::ValueStorage;

pub(in crate::appliance) trait LayoutSelection {
    fn take(
        &mut self,
        placement: &c::PlacementId,
    ) -> Result<super::super::software::PreparedSoftwareOperation, PreparationRefusal>;
    fn finish(&mut self) -> Result<(), PreparationRefusal>;
}
#[derive(Clone, Copy)]
enum Role {
    Tick,
    Pulse,
    Software,
}
struct Slot {
    node: usize,
    placement: c::PlacementId,
    role: Role,
    configuration_bytes: usize,
}
/// Prepared only from the verified complete Plan. It retains no rich placement
/// contracts. Native ownership must be bound while the caller still has Plan.
pub struct ApplicationLayout {
    pub lowered: LoweredPlanFragment,
    pub tick_node: k::NodeId,
    pub pulse_node: k::NodeId,
    slots: Vec<Slot>,
    count: u64,
    period_ms: u64,
}
impl ApplicationLayout {
    pub fn from_plan(
        plan: &c::Plan,
        count: u64,
        period_ms: u64,
    ) -> Result<Self, PreparationRefusal> {
        if !c::verify_plan(plan)
            || plan.fragments.len() != 1
            || !plan.activations.is_empty()
            || !plan.activation_preparations.is_empty()
        {
            return Err(PreparationRefusal::Plan);
        }
        let fragment = &plan.fragments[0];
        if fragment.placements.len() != N
            || fragment.startup_order.len() != N
            || !fragment.shared_pools.is_empty()
        {
            return Err(PreparationRefusal::Geometry);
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
        let mut slots = Vec::with_capacity(N);
        let mut pulse_node = None;
        let mut tick_node = None;
        for placement in &fragment.startup_order {
            let node = lowered
                .identity
                .node_for_placement(placement)
                .ok_or(PreparationRefusal::Geometry)?;
            let covered = covered
                .get_mut(usize::from(node.0))
                .ok_or(PreparationRefusal::Geometry)?;
            if *covered {
                return Err(PreparationRefusal::Geometry);
            }
            *covered = true;
            let gear = fragment
                .placements
                .iter()
                .find(|g| &g.placement_id == placement)
                .ok_or(PreparationRefusal::Geometry)?;
            let role = if gear.kind_id.as_str() == conduit_time::TICK_KIND {
                if tick_node.replace(node).is_some() {
                    return Err(PreparationRefusal::Geometry);
                }
                let cadence = conduit_time::parse_tick_configuration(&gear.configuration)
                    .map_err(|_| PreparationRefusal::Source)?;
                if (cadence.count, cadence.period_ms) != (count, period_ms) {
                    return Err(PreparationRefusal::Source);
                }
                Role::Tick
            } else if gear.kind_id.as_str() == conduit_pulse_capture::PULSE_READ_KIND {
                if pulse_node.replace(node).is_some() {
                    return Err(PreparationRefusal::Geometry);
                }
                Role::Pulse
            } else {
                Role::Software
            };
            slots.push(Slot {
                node: usize::from(node.0),
                placement: placement.clone(),
                role,
                configuration_bytes: gear
                    .configuration
                    .iter()
                    .map(|entry| match &entry.value {
                        c::ConfigurationValue::Text(text) => text.len(),
                        _ => 0,
                    })
                    .sum(),
            });
        }
        if covered.contains(&false) {
            return Err(PreparationRefusal::Geometry);
        }
        Ok(Self {
            lowered,
            slots,
            tick_node: tick_node.ok_or(PreparationRefusal::Geometry)?,
            pulse_node: pulse_node.ok_or(PreparationRefusal::Geometry)?,
            count,
            period_ms,
        })
    }
    /// Only this application's audited effect-free software constructors may
    /// prepare out of startup order. Stable largest-first preparation preserves
    /// the complete lowered execution tables and each driver's exact node.
    pub(in crate::appliance) fn prepare_large_software_first(&mut self) {
        self.slots
            .sort_by_key(|slot| core::cmp::Reverse(slot.configuration_bytes));
    }
    pub(in crate::appliance) fn build(
        self,
        software: &mut impl LayoutSelection,
    ) -> Result<PreparedAppliance, PreparationRefusal> {
        let lowered = self.lowered;
        let nodes = core::array::from_fn(|i| {
            let rich = lowered.node_specs[i];
            k::scheduler::NodeSpec {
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
        let mut selectors: [Option<PreparedCanonicalSelector>; N] = core::array::from_fn(|_| None);
        let mut drivers: [Option<Driver>; N] = core::array::from_fn(|_| None);
        for slot in self.slots {
            drivers[slot.node] = Some(match slot.role {
                // Bind the prepared Tick after every software factory passes.
                Role::Tick => continue,
                Role::Pulse => Driver::Native(CaptureBack::pulse(1024)),
                Role::Software => {
                    let operation = software.take(&slot.placement)?;
                    selectors[slot.node] = operation.selector;
                    operation.driver
                }
            });
        }
        software.finish()?;
        // No Play or native effect starts before complete kernel admission.
        let mut values =
            super::super::prepare_value_storage().map_err(|_| PreparationRefusal::Storage)?;
        let wait = values
            .store(&c::encode_monotonic_duration(self.period_ms))
            .map_err(|_| PreparationRefusal::Storage)?;
        drivers[usize::from(self.tick_node.0)] = Some(Driver::Tick(
            conduit_time::TickBack::counted(wait, self.count).ok_or(PreparationRefusal::Storage)?,
        ));
        let drivers = drivers.map(|driver| driver.expect("layout covers every node"));
        let sign_bytes = lowered.sign_bytes;
        let sign_slots = lowered.sign_items.max(
            u16::try_from((sign_bytes as usize).div_ceil(core::mem::size_of::<k::KernelEvent>()))
                .map_err(|_| PreparationRefusal::Storage)?,
        );
        let kernel = ApplianceKernel::new_boxed_with_active_counts_and_host_calls(
            N,
            C,
            nodes,
            cords,
            routes,
            calls,
            drivers,
            values,
            k::HostedSignLog::new(sign_slots, sign_bytes)
                .map_err(|_| PreparationRefusal::Storage)?,
        )
        .map_err(|_| PreparationRefusal::Storage)?;
        Ok(PreparedAppliance {
            kernel,
            selectors,
            lowered,
            tick_node: self.tick_node,
            pulse_node: self.pulse_node,
        })
    }
}
