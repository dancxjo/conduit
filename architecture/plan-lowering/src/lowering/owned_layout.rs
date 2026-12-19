//! Borrowed requested-allocation accounting for the common local materializer.
//! This is storage shape, not Plan verification or allocator confinement.
use super::*;
use conduit_core::PlannedConnection;
use core::mem::size_of;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FragmentLoweringLayout {
    pub retained_owned_bytes: usize,
    pub refusal_owned_bytes: usize,
    pub nodes: usize,
    pub cords: usize,
    pub fore_ports: usize,
    pub route_targets: usize,
    pub queue_slots: u16,
    pub value_bytes: u32,
}

struct Bytes(usize);
impl Bytes {
    fn add(&mut self, n: usize) -> Result<(), LoweringError> {
        self.0 = self
            .0
            .checked_add(n)
            .ok_or(LoweringError::CapacityOverflow)?;
        Ok(())
    }
    fn table<T>(&mut self, n: usize) -> Result<(), LoweringError> {
        let bytes = n
            .checked_mul(size_of::<T>())
            .filter(|n| *n <= isize::MAX as usize)
            .ok_or(LoweringError::CapacityOverflow)?;
        self.add(bytes)
    }
}

/// No heap allocation, validation bypass, or borrowed status-as-authority.
/// Retired State/fusion/pool, remote connections, resource transfer with nested payloads and terminal-profile layouts
/// remain available through the ordinary entrances but have no funded receipt
/// here until their nested owners are accounted independently.
pub fn fragment_lowering_layout(
    fragment: &PlanFragment,
) -> Result<FragmentLoweringLayout, LoweringError> {
    owned_layout(fragment, false)
}

/// Account for lowering ordinary remote Cords and their sealed Line candidates.
/// The returned footprint covers the lowered fragment, with transport and
/// scheduler backing accounted separately by the installing Host.
pub fn remote_fragment_lowering_layout(
    fragment: &PlanFragment,
) -> Result<FragmentLoweringLayout, LoweringError> {
    owned_layout(fragment, true)
}

fn owned_layout(
    fragment: &PlanFragment,
    allow_remote: bool,
) -> Result<FragmentLoweringLayout, LoweringError> {
    if fragment.states.iter().any(|state| state.retained.is_some())
        || !fragment.shared_pools.is_empty()
        || !fragment.execution_fusions.is_empty()
        || !fragment.execution_regions.is_empty()
        || fragment.placements.iter().any(|p| {
            p.terminal_transductions
                .iter()
                .any(|profile| !allow_remote || !compact_terminal_profile(profile))
                || p.resources.iter().any(|r| r.protected.is_some())
        })
        || fragment.connections.iter().any(|c| {
            c.resource.as_ref().is_some_and(|resource| {
                allow_remote
                    || resource.contract.mobility != conduit_core::ResourcePortMobility::HostLocal
                    || resource.source_binding.protected.is_some()
                    || resource.source_binding.compute.is_some()
                    || resource.source_binding.content.is_some()
            })
        })
        || !allow_remote
            && fragment.connections.iter().any(|c| {
                c.selected_line.is_some()
                    || !c.admitted_lines.is_empty()
                    || !fragment
                        .placements
                        .iter()
                        .any(|p| p.placement_id == c.source_placement_id)
                    || !fragment
                        .placements
                        .iter()
                        .any(|p| p.placement_id == c.sink_placement_id)
            })
        || fragment.fore_ports.iter().any(|f| {
            f.value_contract
                .as_ref()
                .is_some_and(|c| !c.constraints.is_empty())
                || fragment
                    .placements
                    .iter()
                    .find(|p| p.placement_id == f.placement_id)
                    .is_none_or(|p| !p.realization_properties.is_empty())
        })
    {
        return Err(LoweringError::UnsupportedOwnedLayout);
    }
    let n = fragment.placements.len();
    let c = fragment
        .connections
        .len()
        .checked_add(fragment.fore_ports.len())
        .ok_or(LoweringError::CapacityOverflow)?;
    let f = fragment.fore_ports.len();
    let mut bytes = Bytes(0);
    bytes.table::<LoweredState>(fragment.states.len())?;
    let mut state_refusal = 0;
    for state in &fragment.states {
        bytes.add(
            state
                .local_clone_backing_bytes()
                .ok_or(LoweringError::UnsupportedOwnedLayout)?,
        )?;
        state_refusal = state_refusal.max(state.state_id.as_str().len());
    }
    bytes.table::<LoweredNode>(n)?;
    bytes.table::<NodeSpec<FIXED_KERNEL_STORAGE_PORTS_PER_NODE>>(n)?;
    bytes.table::<(NodeId, PlacementId)>(n)?;
    bytes.table::<LoweredCord>(c)?;
    bytes.table::<(CordId, ConnectionId)>(c)?;
    // These exact-capacity vectors are retained even for a zero-length local table.
    bytes.table::<LoweredRemoteEndpoint>(super::remote::candidate_capacity(fragment)?)?;
    bytes.table::<LoweredResourceCord>(fragment.connections.len())?;
    bytes.table::<(NodeId, ResourceId, ConnectionId)>(
        fragment
            .connections
            .iter()
            .filter(|c| c.resource.is_some())
            .count(),
    )?;
    bytes.table::<LoweredForePort>(f)?;
    bytes.table::<KernelForeEndpointIdentity>(f)?;
    bytes.table::<LoweredRoute>(c)?;
    bytes.table::<LoweredSign>(fragment.expected_sign.len())?;
    bytes.add(fragment.plan_id.as_str().len())?;
    bytes.add(fragment.fragment_id.as_str().len())?;
    let mut refusal = state_refusal;
    for p in &fragment.placements {
        bytes.add(p.placement_id.as_str().len())?; // node
        bytes.add(p.placement_id.as_str().len())?; // identity map
        refusal = refusal.max(p.placement_id.as_str().len());
        for ports in [&p.inputs, &p.outputs] {
            bytes.table::<LoweredPort>(ports.len())?;
            bytes.table::<KernelPortIdentity>(ports.len())?;
            for port in ports {
                bytes.add(port.port_id.as_str().len())?;
                bytes.add(port.port_id.as_str().len())?;
                bytes.add(port.value_kind.as_str().len())?;
                if let Some(kind) = &port.abnormal_kind {
                    bytes.add(kind.as_str().len())?;
                }
                refusal = refusal.max(
                    p.placement_id
                        .as_str()
                        .len()
                        .checked_add(port.port_id.as_str().len())
                        .ok_or(LoweringError::CapacityOverflow)?,
                );
            }
        }
        bytes.table::<LoweredTerminalTransduction>(p.terminal_transductions.len())?;
        for profile in &p.terminal_transductions {
            bytes.add(profile.input_port_id.as_str().len())?;
            bytes.add(profile.output_port_id.as_str().len())?;
        }
        bytes.table::<LoweredHostCall>(p.host_calls.len())?;
        bytes.table::<(NodeId, HostCallId, HostCallContractId)>(p.host_calls.len())?;
        for call in &p.host_calls {
            bytes.add(call.contract_id.as_str().len())?;
            bytes.add(call.contract_id.as_str().len())?;
            if let Some(kind) = &call.target_kind {
                bytes.add(kind.as_str().len())?;
            }
        }
        bytes.table::<LoweredResource>(p.resources.len())?;
        bytes.table::<(NodeId, ResourceId, PlanResourceBinding)>(p.resources.len())?;
        for resource in &p.resources {
            bytes.add(resource.pool_id.as_str().len())?;
            bytes.add(resource.class_id.as_str().len())?;
            // The lowered kernel binding is inline. The identity map owns
            // one clone of the checked compute entitlement and content residence.
            if let Some(compute) = &resource.compute {
                bytes.add(compute.architecture_base_id.as_str().len())?;
                if let Some(topology) = &compute.topology_group_id {
                    bytes.add(topology.as_str().len())?;
                }
                if let Some(performance) = &compute.performance_class {
                    bytes.add(performance.as_str().len())?;
                }
            }
            if let Some(content) = &resource.content {
                for text in [
                    content.contract.content_profile.as_str(),
                    content.owner_host.as_str(),
                    content.owner_boot.as_str(),
                    content.base_id.as_str(),
                    content.residence_profile.as_str(),
                ] {
                    bytes.add(text.len())?;
                }
            }
        }
    }
    let mut slots = 0u16;
    let mut values = 0u32;
    let mut sources = 0usize;
    for connection in &fragment.connections {
        bytes.add(connection.connection_id.as_str().len())?;
        bytes.add(connection.connection_id.as_str().len())?;
        refusal = refusal.max(connection.connection_id.as_str().len());
        let source = fragment
            .placements
            .iter()
            .any(|placement| placement.placement_id == connection.source_placement_id);
        let sink = fragment
            .placements
            .iter()
            .any(|placement| placement.placement_id == connection.sink_placement_id);
        sources += usize::from(source);
        if allow_remote {
            if source == sink {
                if !source
                    || connection.selected_line.is_some()
                    || !connection.admitted_lines.is_empty()
                {
                    return Err(LoweringError::UnsupportedOwnedLayout);
                }
            } else {
                remote_connection_bytes(&mut bytes, fragment, connection, source)?;
            }
        }
        if let Some(resource) = &connection.resource {
            // Local resource Cords retain their own descriptive contract and
            // plain binding. The bearer remains in the Host capability table.
            for text in [
                resource.contract.port_id.as_str(),
                resource.contract.class_id.as_str(),
                resource.source_binding.pool_id.as_str(),
                resource.source_binding.class_id.as_str(),
            ] {
                bytes.add(text.len())?;
            }
        }
        slots = slots
            .checked_add(connection.item_capacity)
            .ok_or(LoweringError::CapacityOverflow)?;
        values = values
            .checked_add(connection.byte_capacity)
            .ok_or(LoweringError::CapacityOverflow)?;
    }
    let targets = sources
        .checked_add(
            fragment
                .fore_ports
                .iter()
                .filter(|f| f.direction == PortDirection::Output)
                .count(),
        )
        .ok_or(LoweringError::CapacityOverflow)?;
    bytes.table::<RouteTarget>(targets)?;
    for fore in &fragment.fore_ports {
        let id = 10usize
            .checked_add(fore.front_port_id.as_str().len())
            .and_then(|n| n.checked_add(fore.placement_id.as_str().len()))
            .and_then(|n| n.checked_add(fore.gear_port_id.as_str().len()))
            .ok_or(LoweringError::CapacityOverflow)?;
        bytes.add(id)?;
        bytes.add(id)?; // cord and identity
        bytes.add(fore.front_port_id.as_str().len())?;
        bytes.add(fore.front_port_id.as_str().len())?;
        bytes.add(fore.value_kind.as_str().len())?;
        bytes.add(fore.value_kind.as_str().len())?;
        if let Some(kind) = &fore.abnormal_kind {
            bytes.add(kind.as_str().len())?;
        }
        if let Some(contract) = &fore.value_contract {
            bytes.add(contract.value_kind.as_str().len())?;
        }
        // Materialization clones this once into LoweredForePort. Its identity
        // map retains only Fore IDs/kinds, not a second Line or endpoint clone.
        if let Some(line) = &fore.selected_line {
            line_bytes(&mut bytes, line)?;
        }
        refusal = refusal.max(fore.front_port_id.as_str().len());
        slots = slots
            .checked_add(fore.item_capacity)
            .ok_or(LoweringError::CapacityOverflow)?;
        values = values
            .checked_add(fore.byte_capacity)
            .ok_or(LoweringError::CapacityOverflow)?;
    }
    for sign in &fragment.expected_sign {
        match sign {
            ExpectedSign::PlacementPrepared(id) | ExpectedSign::PlacementTerminal(id) => {
                bytes.add(id.as_str().len())?
            }
            ExpectedSign::ConnectionTerminal(id) => bytes.add(id.as_str().len())?,
            ExpectedSign::PlanFragmentReceived | ExpectedSign::PlanTerminal => {}
        }
    }
    Ok(FragmentLoweringLayout {
        retained_owned_bytes: bytes.0,
        refusal_owned_bytes: refusal,
        nodes: n,
        cords: c,
        fore_ports: f,
        route_targets: targets,
        queue_slots: slots,
        value_bytes: values,
    })
}

fn remote_connection_bytes(
    bytes: &mut Bytes,
    fragment: &PlanFragment,
    connection: &PlannedConnection,
    source: bool,
) -> Result<(), LoweringError> {
    let candidates = &connection.admitted_lines;
    if candidates.is_empty() || connection.selected_line.as_ref() != candidates.first() {
        return Err(LoweringError::UnsupportedOwnedLayout);
    }
    bytes.table::<(RemoteEndpointId, ConnectionId)>(candidates.len())?;
    for candidate in candidates {
        let binding = &candidate.binding;
        let (local, peer) = if source {
            (&binding.source, &binding.sink)
        } else {
            (&binding.sink, &binding.source)
        };
        if binding.base.as_str() == conduit_core::LOCAL_BASE_IMPLEMENTATION_ID
            || local.host_id != fragment.host_id
            || local.boot_id != fragment.boot_id
        {
            return Err(LoweringError::UnsupportedOwnedLayout);
        }
        let peer_fragment = super::fragment_id_for_host(fragment, &peer.host_id)?;
        bytes.add(connection.connection_id.as_str().len())?; // endpoint
        bytes.add(connection.connection_id.as_str().len())?; // identity map
        bytes.add(fragment.fragment_id.as_str().len())?;
        bytes.add(peer_fragment.as_str().len())?;
        bytes.add(connection.value_kind.as_str().len())?;
        for endpoint in [local, peer] {
            bytes.add(endpoint.host_id.as_str().len())?;
            bytes.add(endpoint.boot_id.as_str().len())?;
            bytes.add(endpoint.endpoint_id.as_str().len())?;
        }
        line_bytes(bytes, candidate)?;
    }
    Ok(())
}

fn line_bytes(bytes: &mut Bytes, line: &AdmittedLine) -> Result<(), LoweringError> {
    let binding = &line.binding;
    for value in [
        line.line_id.as_str(),
        binding.binding_id.as_str(),
        binding.source.host_id.as_str(),
        binding.source.boot_id.as_str(),
        binding.source.endpoint_id.as_str(),
        binding.sink.host_id.as_str(),
        binding.sink.boot_id.as_str(),
        binding.sink.endpoint_id.as_str(),
        binding.base.as_str(),
        binding.base_instance_id.as_str(),
    ] {
        bytes.add(value.len())?;
    }
    if let conduit_core::LinkCredentialReference::Opaque(id) = &binding.credential {
        bytes.add(id.as_str().len())?;
    }
    if let conduit_core::LinkAuthorityReference::Grant(id) = &binding.authority {
        bytes.add(id.as_str().len())?;
    }
    Ok(())
}

// These ordinary terminal behaviors retain only the two exact Port IDs.
// Domain-specific and cancellation disposition identities need separate accounting.
fn compact_terminal_profile(profile: &conduit_core::TerminalTransductionProfile) -> bool {
    use conduit_core::{
        AbnormalTerminalTransduction, CancellationTransduction, NormalCloseTransduction,
    };
    !matches!(
        profile.normal_close,
        NormalCloseTransduction::DomainSpecific { .. }
    ) && !matches!(
        profile.abnormal,
        AbnormalTerminalTransduction::DomainSpecific { .. }
    ) && matches!(
        profile.cancellation,
        CancellationTransduction::NotCancellable
    )
}
