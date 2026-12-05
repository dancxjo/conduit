//! Requested heap ownership of the exact planned-session descriptor.
use super::*;

impl SessionBinding {
    /// String backing retained by one binding built from this route. The
    /// caller separately accounts for the owner holding the binding and
    /// verifies that the route and frame limits are admitted.
    pub fn planned_owned_backing_bytes(
        plan: &PlanId,
        source_fragment: &FragmentId,
        sink_fragment: &FragmentId,
        connection: &PlannedConnection,
        line: &AdmittedLine,
    ) -> Result<usize, WireError> {
        let link = &line.binding;
        let identity_bytes = [
            plan.as_str(),
            source_fragment.as_str(),
            sink_fragment.as_str(),
            connection.connection_id.as_str(),
            connection.value_kind.as_str(),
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
        let abnormal_bytes = connection
            .abnormal_kind
            .as_ref()
            .map_or(0, |kind| kind.as_str().len());
        // Both endpoint Play IDs are independent 32-byte digests in hex.
        identity_bytes
            .iter()
            .try_fold(2 * 64 + abnormal_bytes, |bytes, identity| {
                bytes
                    .checked_add(identity.len())
                    .ok_or(WireError::InvalidLimits)
            })
    }
}
