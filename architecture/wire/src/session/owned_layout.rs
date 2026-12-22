//! Requested heap ownership of exact planned-session descriptors.
use super::*;
use conduit_core::PortDescriptor;

impl SessionBinding {
    /// Count owned strings for one static binding before materialization.
    pub fn planned_owned_backing_bytes(
        plan: &PlanId,
        source_fragment: &FragmentId,
        sink_fragment: &FragmentId,
        connection: &PlannedConnection,
        line: &AdmittedLine,
    ) -> Result<usize, WireError> {
        route_backing(
            plan,
            source_fragment,
            sink_fragment,
            connection.connection_id.as_str().len(),
            &connection.value_kind,
            connection.abnormal_kind.as_ref(),
            line,
        )
    }

    /// Count owned strings for one selected pool binding. This borrows route
    /// facts only; prepare still validates the sealed Plan before binding.
    pub fn selected_pool_owned_backing_bytes(
        plan: &Plan,
        selection: &PoolSelectionEvidence,
        consumer: &PlacementId,
        direction: PoolMemberSessionDirection,
        port: &PortId,
    ) -> Result<usize, WireError> {
        let route = SelectedPoolRoute::borrow(plan, selection, consumer, direction, port)?;
        // Dynamic connection IDs are independent hex-encoded SHA-256 digests.
        route_backing(
            &plan.plan_id,
            route.source_fragment,
            route.sink_fragment,
            64,
            &route.port.value_kind,
            route.port.abnormal_kind.as_ref(),
            route.line,
        )
    }
}

fn route_backing(
    plan: &PlanId,
    source_fragment: &FragmentId,
    sink_fragment: &FragmentId,
    connection_id_bytes: usize,
    value_kind: &KindId,
    abnormal_kind: Option<&KindId>,
    line: &AdmittedLine,
) -> Result<usize, WireError> {
    let link = &line.binding;
    let identity_bytes = [
        plan.as_str(),
        source_fragment.as_str(),
        sink_fragment.as_str(),
        value_kind.as_str(),
        line.line_id.as_str(),
        link.binding_id.as_str(),
        link.base.as_str(),
        link.base_instance_id.as_str(),
        link.source.host_id.as_str(),
        link.source.boot_id.as_str(),
        link.source.endpoint_id.as_str(),
        link.sink.host_id.as_str(),
        link.sink.boot_id.as_str(),
        link.sink.endpoint_id.as_str(),
        // LineAttachment and SessionEndpointIdentity each own Host/Boot.
        link.source.host_id.as_str(),
        link.source.boot_id.as_str(),
        link.sink.host_id.as_str(),
        link.sink.boot_id.as_str(),
    ];
    let abnormal_bytes = abnormal_kind.map_or(0, |kind| kind.as_str().len());
    // Both endpoint Play IDs are independent hex-encoded SHA-256 digests.
    identity_bytes
        .iter()
        .try_fold(2 * 64 + abnormal_bytes, |bytes, identity| {
            bytes.checked_add(identity.len())
        })
        .and_then(|bytes| bytes.checked_add(connection_id_bytes))
        .ok_or(WireError::InvalidLimits)
}

pub(super) struct SelectedPoolRoute<'a> {
    pub(super) source_fragment: &'a FragmentId,
    pub(super) sink_fragment: &'a FragmentId,
    pub(super) port: &'a PortDescriptor,
    pub(super) limits: SessionLimits,
    pub(super) line: &'a AdmittedLine,
}

impl<'a> SelectedPoolRoute<'a> {
    pub(super) fn borrow(
        plan: &'a Plan,
        selection: &PoolSelectionEvidence,
        consumer_placement_id: &PlacementId,
        direction: PoolMemberSessionDirection,
        port_id: &PortId,
    ) -> Result<Self, WireError> {
        if selection.plan_id != plan.plan_id
            || selection.disposition != PoolSelectionDisposition::Selected
        {
            return Err(WireError::InvalidSession);
        }
        let realization_index = usize::from(
            selection
                .selected_realization
                .ok_or(WireError::InvalidSession)?,
        );
        let pool = exact_pool(plan, &selection.pool_id)?;
        if !pool.member_sessions_required || !pool.consumers.contains(consumer_placement_id) {
            return Err(WireError::InvalidSession);
        }
        let realization = pool
            .realization_envelope
            .get(realization_index)
            .ok_or(WireError::InvalidSession)?;
        let consumer = plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.placements)
            .find(|placement| &placement.placement_id == consumer_placement_id)
            .ok_or(WireError::InvalidSession)?;
        let port = match direction {
            PoolMemberSessionDirection::Input => pool.member_front.inputs(),
            PoolMemberSessionDirection::Output => pool.member_front.outputs(),
        }
        .iter()
        .find(|port| &port.port_id == port_id)
        .ok_or(WireError::InvalidSession)?;
        let (source_host, source_boot, sink_host, sink_boot) = match direction {
            PoolMemberSessionDirection::Input => (
                &consumer.host_id,
                &consumer.boot_id,
                &realization.host_id,
                &realization.boot_id,
            ),
            PoolMemberSessionDirection::Output => (
                &realization.host_id,
                &realization.boot_id,
                &consumer.host_id,
                &consumer.boot_id,
            ),
        };
        let mut lines = realization.admitted_lines.iter().filter(|line| {
            line.binding.source.host_id == *source_host
                && line.binding.source.boot_id == *source_boot
                && line.binding.sink.host_id == *sink_host
                && line.binding.sink.boot_id == *sink_boot
        });
        let line = lines
            .next()
            .filter(|_| lines.next().is_none())
            .ok_or(WireError::InvalidSession)?;
        Ok(Self {
            source_fragment: &exact_fragment(plan, source_host, source_boot)?.fragment_id,
            sink_fragment: &exact_fragment(plan, sink_host, sink_boot)?.fragment_id,
            port,
            limits: SessionLimits {
                maximum_in_flight_items: pool.member_limits.queue_item_capacity,
                maximum_payload_bytes: pool.member_limits.queue_byte_capacity,
                maximum_buffered_bytes: pool.member_limits.queue_byte_capacity,
            },
            line,
        })
    }
}
