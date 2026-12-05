//! Finite backing for the installed endpoint owners after exact lowering.
use super::*;
use std::mem::size_of;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteCordSessionLayout {
    pub endpoints: usize,
    pub retained_owned_bytes: usize,
}

impl RemoteCordSessions {
    /// Borrow the original Plan and lowered identities without allocating.
    /// Channel crypto, carrier buffers, and the lowering itself have their
    /// own backing obligations.
    pub fn owned_layout(
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
    ) -> Result<RemoteCordSessionLayout, &'static str> {
        let endpoints = lowered.remote_endpoints.len();
        if endpoints > MAXIMUM_REMOTE_ENDPOINTS {
            return Err("std fragment exceeds the remote Cord endpoint bound");
        }
        let mut retained_owned_bytes = endpoints * size_of::<RemoteCordSession>();
        for (index, remote) in lowered.remote_endpoints.iter().enumerate() {
            if lowered.remote_endpoints[..index]
                .iter()
                .any(|prior| prior.endpoint == remote.endpoint)
            {
                return Err("std fragment repeats a remote endpoint identity");
            }
            let (connection, _) = session_connection(fragment, remote)?;
            let owned = SessionBinding::planned_owned_backing_bytes(
                &fragment.plan_id,
                &remote.source_fragment_id,
                &remote.sink_fragment_id,
                connection,
                &remote.line,
            )
            .map_err(|_| "remote Cord binding backing overflow")?;
            // RemoteCordSession reads metadata while its machine mutates. Each
            // currently owns the exact same immutable binding strings.
            retained_owned_bytes = owned
                .checked_mul(2)
                .and_then(|bytes| retained_owned_bytes.checked_add(bytes))
                .ok_or("remote Cord session backing overflow")?;
        }
        Ok(RemoteCordSessionLayout {
            endpoints,
            retained_owned_bytes,
        })
    }
}
