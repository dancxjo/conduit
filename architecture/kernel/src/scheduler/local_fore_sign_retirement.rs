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
    /// On ordered ingress the admitted watermark minus queued values is the
    /// consumption watermark. A cancelled or coalescing queue cannot prove it.
    pub fn ordered_ingress_consumed_before(
        &self,
        endpoint: RemoteEndpointId,
        cord: CordId,
    ) -> Result<u64, SchedulerError> {
        let index = usize::from(cord.0);
        let spec = self
            .cord_specs
            .get(index)
            .filter(|_| index < self.active_cords)
            .ok_or(SchedulerError::InvalidRemoteCordAccess)?;
        if self.cancelled
            || spec.source != CordEndpoint::Remote(endpoint)
            || spec.sink_local().is_none()
            || spec.pressure_policy != AssignedPressurePolicy::PreserveOrder
        {
            return Err(SchedulerError::InvalidRemoteCordAccess);
        }
        let state = &self.cords[index];
        state
            .next_remote_sequence
            .checked_sub(u64::from(state.len))
            .ok_or(SchedulerError::RemoteSequenceRejected)
    }

    /// Reclaim only payload Signs through an exact confirmed delivery. The
    /// original sequence stays current and the retention gap records the loss.
    pub fn retire_confirmed_remote_delivery(
        &mut self,
        endpoint: RemoteEndpointId,
        cord: CordId,
        direction: crate::RemoteCordDirection,
        sequence: u64,
    ) -> Result<u16, SchedulerError> {
        let before = sequence
            .checked_add(1)
            .ok_or(SchedulerError::RemoteSequenceRejected)?;
        let result = match direction {
            crate::RemoteCordDirection::Ingress => {
                if before > self.ordered_ingress_consumed_before(endpoint, cord)? {
                    return Err(SchedulerError::RemoteDeliveryRejected);
                }
                crate::local_fore_sign_storage::retire_ingress(
                    &mut self.signs,
                    endpoint,
                    cord,
                    before,
                )
            }
            crate::RemoteCordDirection::Egress => {
                let index = usize::from(cord.0);
                let spec = self
                    .cord_specs
                    .get(index)
                    .filter(|_| index < self.active_cords)
                    .ok_or(SchedulerError::InvalidRemoteCordAccess)?;
                if self.cancelled
                    || spec.sink != CordEndpoint::Remote(endpoint)
                    || !matches!(spec.source, CordEndpoint::Local { .. })
                    || before > self.cords[index].next_remote_sequence
                {
                    return Err(SchedulerError::RemoteDeliveryRejected);
                }
                crate::local_fore_sign_storage::retire_egress(
                    &mut self.signs,
                    endpoint,
                    cord,
                    before,
                )
            }
        };
        result.map_err(SchedulerError::Sign)
    }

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
