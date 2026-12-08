use super::*;
use crate::HostedSignLog;

impl<
        D,
        S,
        const N: usize,
        const C: usize,
        const P: usize,
        const Q: usize,
        const R: usize,
        const T: usize,
        const H: usize,
        const W: usize,
    > FixedScheduler<D, S, HostedSignLog, N, C, P, Q, R, T, H, W>
where
    D: StepBack<P>,
    S: ValueStorage,
{
    /// Retire admitted evidence for a locally settled ingress. The Host
    /// must establish that this endpoint is a local Fore of the exact Plan.
    /// Remote Line evidence continues to follow its existing retention rules.
    pub fn retire_settled_local_ingress(
        &mut self,
        endpoint: RemoteEndpointId,
        cord: CordId,
    ) -> Result<u16, SchedulerError> {
        let index = usize::from(cord.0);
        let spec = self
            .cord_specs
            .get(index)
            .filter(|_| index < self.active_cords)
            .ok_or(SchedulerError::InvalidRemoteCordAccess)?;
        if spec.source != CordEndpoint::Remote(endpoint) {
            return Err(SchedulerError::InvalidRemoteCordAccess);
        }
        let (sink, _) = spec
            .sink_local()
            .ok_or(SchedulerError::InvalidRemoteCordAccess)?;
        let state = &self.cords[index];
        if self.cancelled
            || state.len != 0
            || self.pending_host_slots[usize::from(sink.0)].is_some()
        {
            return Ok(0);
        }
        crate::local_fore_sign_storage::retire_ingress(
            &mut self.signs,
            endpoint,
            cord,
            state.next_remote_sequence,
        )
        .map_err(SchedulerError::Sign)
    }
    /// Retain the latest delivered local Fore value and retire older settled
    /// lifecycles. The Host checks that the exact Fore has no selected Line.
    pub fn retire_settled_local_egress(
        &mut self,
        endpoint: RemoteEndpointId,
        cord: CordId,
    ) -> Result<u16, SchedulerError> {
        let index = usize::from(cord.0);
        let spec = self
            .cord_specs
            .get(index)
            .filter(|_| index < self.active_cords)
            .ok_or(SchedulerError::InvalidRemoteCordAccess)?;
        if spec.sink != CordEndpoint::Remote(endpoint)
            || !matches!(spec.source, CordEndpoint::Local { .. })
        {
            return Err(SchedulerError::InvalidRemoteCordAccess);
        }
        let keep_latest = self.cords[index].next_remote_sequence.saturating_sub(1);
        crate::local_fore_sign_storage::retire_egress(&mut self.signs, endpoint, cord, keep_latest)
            .map_err(SchedulerError::Sign)
    }
}
