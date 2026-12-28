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
    // When there are two compute lanes plus a dedicated receiver, never
    // co-locate an independent Back with the serialized effect clients.
    let dedicated = present && lanes == 3;
    let compute = lanes - usize::from(dedicated);
    if count < compute {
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
    let mut components = 0;
    let mut first_size = 0;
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
        components += 1;
        if components == 1 {
            first_size = sorted.len();
        }
    }
    if present && matches!(lanes, 2 | 4) && components == 2 && first_size == count - first_size {
        if let Some(paired) = balance_receivers(fragment, &sorted[..first_size], lanes) {
            return Ok(paired);
        }
    }
    let mut ordered = sorted.into_iter().map(|i| order[i].clone());
    let mut groups: Vec<Vec<PlacementId>> = Vec::with_capacity(lanes);
    if dedicated {
        groups.push(Vec::new());
    }
    for lane in 0..compute {
        let count = count / compute + usize::from(lane < count % compute);
        groups.push(ordered.by_ref().take(count).collect());
    }
    groups[0].extend(pinned);
    Ok(groups)
}

/// With two equally sized independent components, assigning all Face clients
/// after the cut can add a full round of receiver visits to only one worker.
/// Balance the number of visits for paired terminal fan-out. Keep every edge
/// local or directed from a higher lane to a lower lane. The ordinary startup
/// and admission checks still decide whether the resulting Plan is legal.
fn balance_receivers(
    fragment: &PlanFragment,
    first: &[usize],
    lanes: usize,
) -> Option<Vec<Vec<PlacementId>>> {
    use alloc::collections::BTreeSet;
    let left: BTreeSet<_> = first.iter().map(|&i| &fragment.startup_order[i]).collect();
    // A pair must take exactly one item from the same upstream output.
    let mut inputs = BTreeMap::new();
    for c in &fragment.connections {
        inputs
            .entry(&c.sink_placement_id)
            .and_modify(|v| *v = None)
            .or_insert(Some((&c.source_placement_id, &c.source_port_id)));
    }
    let mut endpoints = [BTreeSet::new(), BTreeSet::new()];
    let mut shapes: [Vec<_>; 2] = Default::default();
    let mut sources = [0usize; 2];
    let mut upstream = None;
    for p in &fragment.placements {
        let id = &p.placement_id;
        if p.outputs.is_empty() {
            let side = usize::from(!p.is_local_presentation_sink());
            if p.inputs.len() != 1 || !endpoints[side].insert((*inputs.get(id)?)?) {
                return None;
            }
        }
        if !p.is_local_presentation_sink() {
            let side = usize::from(left.contains(id));
            shapes[side].push((p.inputs.len(), p.outputs.len()));
            if p.inputs.is_empty() {
                // Keep the first producer in dense kernel order beside its
                // consumers. Later producers can feed the receiver lane.
                upstream.get_or_insert(side);
                sources[side] += 1;
            }
        }
    }
    let upstream = upstream?;
    if endpoints[0] != endpoints[1]
        || shapes[0] != shapes[1]
        || sources.iter().sum::<usize>() != endpoints[0].len()
    {
        return None;
    }
    let mut groups = alloc::vec![Vec::new();lanes];
    for p in &fragment.placements {
        let side = usize::from(left.contains(&p.placement_id));
        let lane = if p.is_local_presentation_sink() {
            0
        } else if lanes == 4 {
            // Both kinds of receivers have dedicated lanes. Keep each
            // computation and its producers together.
            if p.outputs.is_empty() {
                1
            } else {
                2 + side
            }
        } else {
            // Every terminal stays beside its producer except for pinned
            // presentations. Move only input-free sources upstream.
            usize::from(side == upstream || p.inputs.is_empty())
        };
        groups[lane].push(p.placement_id.clone());
    }
    let width = fragment.placements.len() / lanes;
    groups.iter().all(|g| g.len() == width).then_some(groups)
}
