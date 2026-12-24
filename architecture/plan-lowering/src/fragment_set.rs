//! Pre-Play numeric composition of exact local plot partitions.
//! Original Plan/fragment identities remain on each partition. This creates
//! neither an authored plot nor a synthetic Plan and performs no scheduling.
use crate::lowering::{
    lower_plan_fragment_for_profile, lower_plan_fragment_for_profile_from_plan,
    KernelStorageProfile, LoweredPlanFragment, LoweringError,
};
use alloc::vec::Vec;
mod backing;
mod layout;
pub use backing::lowered_local_fragment_set_backing_bytes;
use conduit_core::{Plan, PlanFragment, PortDirection, StateLifetime};
use conduit_kernel::{CordEndpoint, RemoteEndpointId, SignExpectationTarget};
pub use layout::{
    lower_local_fragment_set_from_plans_with_limit, lower_local_fragment_set_layout_from_plans,
    FragmentSetLayout,
};

#[derive(Clone, Copy, Debug)]
pub struct FragmentSetBounds {
    pub fragments: u16,
    pub nodes: u16,
    pub cords: u16,
    pub queue_slots: u16,
    pub value_bytes: u32,
    pub sign_items: u16,
    pub sign_bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FragmentSetError {
    Empty,
    Capacity(FragmentSetCapacityDeficit),
    DifferentHostBootOrGeneration,
    DuplicateFragment,
    RemoteUnsupported,
    StateUnsupported,
    FusionUnsupported,
    SharedPoolUnsupported,
    Fragment(LoweringError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragmentSetCapacityDeficit {
    pub resource: &'static str,
    pub required: u64,
    pub available: u64,
}

#[derive(Debug)]
pub struct LoweredFragmentSet {
    /// Numeric IDs are global to this set; string identities remain original.
    pub partitions: Vec<LoweredPlanFragment>,
    /// Distinct fresh State cells admitted by the selected storage profile.
    pub state_slots: u16,
    pub nodes: u16,
    pub cords: u16,
    pub queue_slots: u16,
    pub value_bytes: u32,
    pub sign_items: u16,
    pub sign_bytes: u32,
}

/// Lower local partitions into disjoint kernel tables. The caller must validate
/// the owning BodyPlan/workset and reserve combined resources before Play.
/// Retained State, fusion, shared pools and remote endpoints need their own
/// cross-partition contracts; they refuse rather than being silently discarded.
pub fn lower_local_fragment_set(
    fragments: &[&PlanFragment],
    profile: KernelStorageProfile,
    bounds: FragmentSetBounds,
) -> Result<LoweredFragmentSet, FragmentSetError> {
    lower_local_fragment_set_with(
        Fragments::Borrowed(fragments),
        profile,
        bounds,
        |_, fragment| lower_plan_fragment_for_profile(fragment, profile),
    )
}

/// Lower local fragments through their complete sealed Plans, preserving
/// activation commitments that fragment-only PlanId verification cannot see.
pub fn lower_local_fragment_set_from_plans(
    plans: &[&Plan],
    profile: KernelStorageProfile,
    bounds: FragmentSetBounds,
) -> Result<LoweredFragmentSet, FragmentSetError> {
    if plans.iter().any(|plan| plan.fragments.len() != 1) {
        return Err(FragmentSetError::Fragment(LoweringError::InvalidFragment));
    }
    lower_local_fragment_set_with(
        Fragments::Plans(plans),
        profile,
        bounds,
        |index, fragment| {
            lower_plan_fragment_for_profile_from_plan(plans[index], &fragment.fragment_id, profile)
        },
    )
}

#[derive(Clone, Copy)]
enum Fragments<'a> {
    Borrowed(&'a [&'a PlanFragment]),
    Plans(&'a [&'a Plan]),
}
impl<'a> Fragments<'a> {
    fn len(self) -> usize {
        match self {
            Self::Borrowed(parts) => parts.len(),
            Self::Plans(plans) => plans.len(),
        }
    }
    fn get(self, index: usize) -> Option<&'a PlanFragment> {
        match self {
            Self::Borrowed(parts) => parts.get(index).copied(),
            Self::Plans(plans) => plans.get(index).and_then(|p| p.fragments.first()),
        }
    }
}
fn lower_local_fragment_set_with(
    fragments: Fragments<'_>,
    profile: KernelStorageProfile,
    bounds: FragmentSetBounds,
    mut lower: impl FnMut(usize, &PlanFragment) -> Result<LoweredPlanFragment, LoweringError>,
) -> Result<LoweredFragmentSet, FragmentSetError> {
    let first = fragments.get(0).ok_or(FragmentSetError::Empty)?;
    if fragments.len() > usize::from(bounds.fragments) {
        return Err(capacity(
            "fragments",
            fragments.len() as u64,
            bounds.fragments.into(),
        ));
    }
    let mut result = LoweredFragmentSet {
        partitions: crate::lowering::reserved(fragments.len())
            .map_err(FragmentSetError::Fragment)?,
        state_slots: 0,
        nodes: 0,
        cords: 0,
        queue_slots: 0,
        value_bytes: 0,
        sign_items: 0,
        sign_bytes: 0,
    };
    let mut route_targets = 0_u16;
    let mut sign_expectations = 0_u16;
    let mut fore_endpoints = 0_u16;
    for index in 0..fragments.len() {
        let fragment = fragments
            .get(index)
            .ok_or(FragmentSetError::Fragment(LoweringError::InvalidFragment))?;
        if fragment.host_id != first.host_id
            || fragment.boot_id != first.boot_id
            || fragment.offer_generation != first.offer_generation
        {
            return Err(FragmentSetError::DifferentHostBootOrGeneration);
        }
        if (0..index).any(|i| {
            fragments.get(i).is_some_and(|prior| {
                prior.plan_id == fragment.plan_id && prior.fragment_id == fragment.fragment_id
            })
        }) {
            return Err(FragmentSetError::DuplicateFragment);
        }
        let mut lowered = lower(index, fragment).map_err(FragmentSetError::Fragment)?;
        if !lowered.remote_endpoints.is_empty()
            || lowered
                .fore_ports
                .iter()
                .any(|fore| fore.selected_line.is_some())
        {
            return Err(FragmentSetError::RemoteUnsupported);
        }
        if lowered.states.iter().any(|state| {
            state.contract.retained.is_some()
                || !(matches!(
                    state.contract.lifetime,
                    StateLifetime::Step | StateLifetime::Play
                ) || (matches!(
                    state.contract.lifetime,
                    StateLifetime::Wake | StateLifetime::Boot
                ) && profile.supports_wake_boot_state_residence())
                    || (state.contract.lifetime == StateLifetime::Body
                        && profile.supports_body_state_residence()))
        }) {
            return Err(FragmentSetError::StateUnsupported);
        }
        // Each partition is individually admitted by the profile above. The
        // same selected cell table must also contain their combined fresh State.
        let next_state_slots = bounded(
            "state-slots",
            result.state_slots,
            count("state-slots", lowered.states.len())?,
            profile
                .state_storage()
                .map_or(0, |(instances, _)| instances),
        )?;
        if !lowered.fusions.is_empty() {
            return Err(FragmentSetError::FusionUnsupported);
        }
        if !lowered.shared_pools.is_empty() {
            return Err(FragmentSetError::SharedPoolUnsupported);
        }
        let next_nodes = bounded(
            "nodes",
            result.nodes,
            count("nodes", lowered.nodes.len())?,
            bounds.nodes,
        )?;
        let next_cords = bounded(
            "cords",
            result.cords,
            count("cords", lowered.cords.len())?,
            bounds.cords,
        )?;
        let next_slots = bounded(
            "queue-slots",
            result.queue_slots,
            lowered.cord_value_slots,
            bounds.queue_slots,
        )?;
        let next_values = result
            .value_bytes
            .checked_add(lowered.cord_value_bytes)
            .filter(|value| *value <= bounds.value_bytes)
            .ok_or_else(|| {
                capacity(
                    "value-bytes",
                    u64::from(result.value_bytes) + u64::from(lowered.cord_value_bytes),
                    bounds.value_bytes.into(),
                )
            })?;
        let next_sign_items = bounded(
            "sign-items",
            result.sign_items,
            lowered.sign_items,
            bounds.sign_items,
        )?;
        let next_sign_bytes = result
            .sign_bytes
            .checked_add(lowered.sign_bytes)
            .filter(|value| *value <= bounds.sign_bytes)
            .ok_or_else(|| {
                capacity(
                    "sign-bytes",
                    u64::from(result.sign_bytes) + u64::from(lowered.sign_bytes),
                    bounds.sign_bytes.into(),
                )
            })?;
        let targets = lowered.routes.iter().try_fold(0_u16, |total, route| {
            add(
                "route-targets",
                total,
                count("route-targets", route.targets.len())?,
            )
        })?;
        let next_targets = add("route-targets", route_targets, targets)?;
        let next_expectations = add(
            "sign-expectations",
            sign_expectations,
            count("sign-expectations", lowered.signs.len())?,
        )?;
        let next_fore_endpoints = add(
            "fore-endpoints",
            fore_endpoints,
            count("fore-endpoints", lowered.fore_ports.len())?,
        )?;
        reindex(
            &mut lowered,
            result.nodes,
            result.cords,
            (result.queue_slots, result.state_slots),
            route_targets,
            sign_expectations,
            fore_endpoints,
        )?;
        result.partitions.push(lowered);
        result.state_slots = next_state_slots;
        result.nodes = next_nodes;
        result.cords = next_cords;
        result.queue_slots = next_slots;
        result.value_bytes = next_values;
        result.sign_items = next_sign_items;
        result.sign_bytes = next_sign_bytes;
        route_targets = next_targets;
        sign_expectations = next_expectations;
        fore_endpoints = next_fore_endpoints;
    }
    Ok(result)
}

fn capacity(resource: &'static str, required: u64, available: u64) -> FragmentSetError {
    FragmentSetError::Capacity(FragmentSetCapacityDeficit {
        resource,
        required,
        available,
    })
}
fn count(resource: &'static str, value: usize) -> Result<u16, FragmentSetError> {
    value
        .try_into()
        .map_err(|_| capacity(resource, value as u64, u16::MAX.into()))
}
fn add(resource: &'static str, left: u16, right: u16) -> Result<u16, FragmentSetError> {
    left.checked_add(right).ok_or_else(|| {
        capacity(
            resource,
            u64::from(left) + u64::from(right),
            u16::MAX.into(),
        )
    })
}
fn bounded(
    resource: &'static str,
    left: u16,
    right: u16,
    maximum: u16,
) -> Result<u16, FragmentSetError> {
    let value = add(resource, left, right)?;
    if value > maximum {
        Err(capacity(resource, value.into(), maximum.into()))
    } else {
        Ok(value)
    }
}
fn endpoint(
    endpoint: &mut CordEndpoint,
    nodes: u16,
    fore_offset: u16,
    expected_fore: Option<RemoteEndpointId>,
) -> Result<(), FragmentSetError> {
    match endpoint {
        CordEndpoint::Local { node, .. } => node.0 = add("node-index", node.0, nodes)?,
        CordEndpoint::Remote(id) if Some(*id) == expected_fore => {
            id.0 = add("fore-endpoint-index", id.0, fore_offset)?;
        }
        CordEndpoint::Remote(_) => return Err(FragmentSetError::RemoteUnsupported),
    }
    Ok(())
}

fn reindex(
    part: &mut LoweredPlanFragment,
    nodes: u16,
    cords: u16,
    slots: (u16, u16),
    targets: u16,
    signs: u16,
    fore_offset: u16,
) -> Result<(), FragmentSetError> {
    for node in &mut part.nodes {
        node.node.0 = add("node-index", node.node.0, nodes)?;
        for port in node.inputs.iter_mut().chain(&mut node.outputs) {
            port.node.0 = add("node-index", port.node.0, nodes)?;
        }
    }
    for spec in &mut part.node_specs {
        for cord in spec.input_cords.iter_mut().flatten() {
            cord.0 = add("cord-index", cord.0, cords)?;
        }
    }
    for cord in &mut part.cords {
        let local_cord = cord.spec.cord;
        let input_fore = part
            .fore_ports
            .iter()
            .find(|fore| fore.cord == local_cord && fore.direction == PortDirection::Input)
            .map(|fore| fore.endpoint);
        let output_fore = part
            .fore_ports
            .iter()
            .find(|fore| fore.cord == local_cord && fore.direction == PortDirection::Output)
            .map(|fore| fore.endpoint);
        cord.spec.cord.0 = add("cord-index", cord.spec.cord.0, cords)?;
        cord.spec.slot_start = add("queue-slot-index", cord.spec.slot_start, slots.0)?;
        endpoint(&mut cord.spec.source, nodes, fore_offset, input_fore)?;
        endpoint(&mut cord.spec.sink, nodes, fore_offset, output_fore)?;
    }
    for route in &mut part.routes {
        route.source_node.0 = add("node-index", route.source_node.0, nodes)?;
        route.range.start = add("route-target-index", route.range.start, targets)?;
        for target in &mut route.targets {
            let output_fore = part
                .fore_ports
                .iter()
                .find(|fore| fore.cord == target.cord && fore.direction == PortDirection::Output)
                .map(|fore| fore.endpoint);
            target.cord.0 = add("cord-index", target.cord.0, cords)?;
            endpoint(&mut target.sink, nodes, fore_offset, output_fore)?;
        }
    }
    for state in &mut part.states {
        state.slot = add("state-slot-index", state.slot, slots.1)?;
        state.node.0 = add("node-index", state.node.0, nodes)?;
    }
    for call in &mut part.host_calls {
        call.node.0 = add("node-index", call.node.0, nodes)?;
    }
    for resource in &mut part.resources {
        resource.node.0 = add("node-index", resource.node.0, nodes)?;
    }
    for resource in &mut part.resource_cords {
        resource.source_node.0 = add("node-index", resource.source_node.0, nodes)?;
        resource.sink_node.0 = add("node-index", resource.sink_node.0, nodes)?;
    }
    for sign in &mut part.signs {
        sign.expectation.0 = add("sign-expectation-index", sign.expectation.0, signs)?;
        match &mut sign.target {
            SignExpectationTarget::Node(node) => node.0 = add("node-index", node.0, nodes)?,
            SignExpectationTarget::Cord(cord) => cord.0 = add("cord-index", cord.0, cords)?,
            SignExpectationTarget::Resource { node, .. } => {
                node.0 = add("node-index", node.0, nodes)?
            }
            SignExpectationTarget::Fragment => {}
        }
    }
    for (node, _) in &mut part.identity.placements {
        node.0 = add("node-index", node.0, nodes)?;
    }
    for port in &mut part.identity.ports {
        port.node.0 = add("node-index", port.node.0, nodes)?;
    }
    for (cord, _) in &mut part.identity.connections {
        cord.0 = add("cord-index", cord.0, cords)?;
    }
    for fore in &mut part.fore_ports {
        fore.endpoint.0 = add("fore-endpoint-index", fore.endpoint.0, fore_offset)?;
        fore.cord.0 = add("cord-index", fore.cord.0, cords)?;
    }
    for fore in &mut part.identity.fore_endpoints {
        fore.endpoint.0 = add("fore-endpoint-index", fore.endpoint.0, fore_offset)?;
        fore.cord.0 = add("cord-index", fore.cord.0, cords)?;
    }
    for (node, _, _) in &mut part.identity.host_calls {
        node.0 = add("node-index", node.0, nodes)?;
    }
    for (node, _, _) in &mut part.identity.resources {
        node.0 = add("node-index", node.0, nodes)?;
    }
    for (node, _, _) in &mut part.identity.resource_connections {
        node.0 = add("node-index", node.0, nodes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_remote_endpoint_is_not_mistaken_for_a_local_fore() {
        let mut foreign = CordEndpoint::Remote(RemoteEndpointId(7));
        assert_eq!(
            endpoint(&mut foreign, 1, 2, Some(RemoteEndpointId(0))),
            Err(FragmentSetError::RemoteUnsupported)
        );
        assert_eq!(foreign, CordEndpoint::Remote(RemoteEndpointId(7)));
    }
}
