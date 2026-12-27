//! Deterministic physical placement for the existing pure Value profile.
//! Readiness and pressure stay with the kernel. Membership in a region
//! neither creates an ordering dependency nor asserts simultaneous execution.
use super::*;
use alloc::collections::BTreeMap;

/// A derived partition never accepts placement decisions from the caller.
/// Keep presentation clients on the receiver lane only when that profile
/// is explicitly requested. No selection authorizes the underlying Host Call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionProfile {
    PureValues,
    SerializedPresentation,
}

/// Partition and seal against initialized lanes in one ownership transfer.
/// Supply one reservation description per lane with empty placements.
/// The sealer validates the immutable draft once before derivation, then
/// verifies the distinct output Plan. Preparation must still check custody.
pub fn derive_partitioned_execution(
    plan: Plan,
    mut lanes: Vec<PartitionedRegionSelection>,
    profile: RegionProfile,
) -> Result<Plan, RegionPlanningError> {
    let present = profile == RegionProfile::SerializedPresentation;
    let fragment = eligible_fragment(&plan, lanes.len(), present)?;
    if lanes.iter().any(|lane| !lane.placements.is_empty()) {
        return Err(RegionPlanningError::InvalidPartition);
    }
    let groups = derive_groups(fragment, lanes.len(), present)?;
    for (lane, ids) in lanes.iter_mut().zip(groups) {
        lane.placements = ids;
    }
    seal_eligible(plan, lanes, present)
}

/// Keep independent connected components together where a balanced cut
/// permits it. Within a component retain the Plan's receiver-first startup
/// order. A cut transfers only an existing Cord, never state or authority.
/// No measured cost or optimality is implied by balancing placement counts.
fn derive_groups(
    fragment: &PlanFragment,
    lanes: usize,
    present: bool,
) -> Result<Vec<Vec<PlacementId>>, RegionPlanningError> {
    use RegionPlanningError::*;
    // A digest commits the supplied list but does not prove its completeness.
    // Reconstruct the semantic edges and check the receiver order below.
    if crate::startup::startup_dependencies(&fragment.placements, &fragment.connections)
        .map_err(|_| InvalidPartition)?
        != fragment.startup_dependencies
    {
        return Err(InvalidPartition);
    }
    let order = &fragment.startup_order;
    if order.len() != fragment.placements.len() || order.len() < lanes {
        return Err(InvalidPartition);
    }
    let index: BTreeMap<_, _> = order.iter().enumerate().map(|(i, id)| (id, i)).collect();
    if index.len() != order.len()
        || fragment
            .placements
            .iter()
            .any(|p| !index.contains_key(&p.placement_id))
    {
        return Err(InvalidPartition);
    }
    let mut pinned = Vec::new();
    let mut seen = alloc::vec![false;order.len()];
    if present {
        for p in fragment
            .placements
            .iter()
            .filter(|p| p.is_local_presentation_sink())
        {
            seen[index[&p.placement_id]] = true;
            pinned.push(p.placement_id.clone());
        }
    }
    let count = order.len() - pinned.len();
    if count < lanes {
        return Err(InvalidPartition);
    }
    let mut edges = alloc::vec![Vec::new();order.len()];
    for cord in &fragment.connections {
        if cord.track != ConnectionTrack::Payload
            || cord.temporal != PortTemporal::Value
            || cord.resource.is_some()
            || cord.selected_line.is_some()
            || !cord.admitted_lines.is_empty()
        {
            return Err(UnsupportedPlan);
        }
        let a = *index
            .get(&cord.source_placement_id)
            .ok_or(InvalidPartition)?;
        let b = *index.get(&cord.sink_placement_id).ok_or(InvalidPartition)?;
        if a <= b {
            return Err(InvalidPartition);
        }
        edges[a].push(b);
        edges[b].push(a);
    }
    // Iterative traversal marks before pushing, so the frontier never
    // exceeds the checked placement count even for fan-out or cycles.
    let mut frontier = Vec::with_capacity(order.len());
    let mut sorted = Vec::with_capacity(order.len());
    for start in 0..order.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        frontier.push(start);
        let first = sorted.len();
        while let Some(node) = frontier.pop() {
            sorted.push(node);
            for &next in &edges[node] {
                if !seen[next] {
                    seen[next] = true;
                    frontier.push(next);
                }
            }
        }
        sorted[first..].sort_unstable();
    }
    let mut ordered = sorted.into_iter().map(|i| order[i].clone());
    let mut groups: Vec<Vec<PlacementId>> = Vec::with_capacity(lanes);
    for lane in 0..lanes {
        let count = count / lanes + usize::from(lane < count % lanes);
        groups.push(ordered.by_ref().take(count).collect());
    }
    groups[0].extend(pinned);
    Ok(groups)
}
