use super::{AssignedPressurePolicy, FixedScheduler, SchedulerError, StepBack};
use crate::{
    confirmed_delivery_signs, CordEndpoint, CordId, HostedSignLog, RemoteCordDirection,
    RemoteEndpointId, ValueStorage,
};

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
    /// Reclaim payload Signs through an exact peer-confirmed egress sequence.
    /// The scheduler's delivery cursor advances only after releasing the value.
    pub fn retire_confirmed_egress_signs(
        &mut self,
        endpoint: RemoteEndpointId,
        cord: CordId,
        sequence: u64,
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
        if self.cancelled || sequence >= self.cords[index].next_remote_sequence {
            return Err(SchedulerError::RemoteDeliveryRejected);
        }
        confirmed_delivery_signs::retire_payload_signs(
            &mut self.signs,
            endpoint,
            cord,
            RemoteCordDirection::Egress,
            sequence + 1,
        )
        .map_err(SchedulerError::Sign)
    }

    /// A local Fore has no peer delivery frame. Its ordered queue is the
    /// authoritative consumption boundary for reclaiming admission Signs.
    pub fn retire_consumed_fore_ingress_signs(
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
        if spec.source != CordEndpoint::Remote(endpoint) || spec.sink_local().is_none() {
            return Err(SchedulerError::InvalidRemoteCordAccess);
        }
        if spec.pressure_policy != AssignedPressurePolicy::PreserveOrder {
            return Ok(0);
        }
        let state = &self.cords[index];
        let consumed_before = state
            .next_remote_sequence
            .checked_sub(u64::from(state.len))
            .ok_or(SchedulerError::RemoteSequenceRejected)?;
        let Some(consumed) = consumed_before.checked_sub(1) else {
            return Ok(0);
        };
        self.retire_confirmed_ingress_signs(endpoint, cord, consumed)
    }

    /// Reclaim admitted Signs for consumed ordered ingress after sending delivery.
    /// Coalescing ingress retains its existing evidence because queue length alone
    /// cannot distinguish consumption from supersession on that Cord.
    pub fn retire_confirmed_ingress_signs(
        &mut self,
        endpoint: RemoteEndpointId,
        cord: CordId,
        sequence: u64,
    ) -> Result<u16, SchedulerError> {
        let index = usize::from(cord.0);
        let spec = self
            .cord_specs
            .get(index)
            .filter(|_| index < self.active_cords)
            .ok_or(SchedulerError::InvalidRemoteCordAccess)?;
        if spec.source != CordEndpoint::Remote(endpoint) || spec.sink_local().is_none() {
            return Err(SchedulerError::InvalidRemoteCordAccess);
        }
        if spec.pressure_policy != AssignedPressurePolicy::PreserveOrder {
            return Ok(0);
        }
        let state = &self.cords[index];
        let consumed_before = state
            .next_remote_sequence
            .checked_sub(u64::from(state.len))
            .ok_or(SchedulerError::RemoteSequenceRejected)?;
        if self.cancelled || sequence >= consumed_before {
            return Err(SchedulerError::RemoteDeliveryRejected);
        }
        confirmed_delivery_signs::retire_payload_signs(
            &mut self.signs,
            endpoint,
            cord,
            RemoteCordDirection::Ingress,
            sequence + 1,
        )
        .map_err(SchedulerError::Sign)
    }
}
