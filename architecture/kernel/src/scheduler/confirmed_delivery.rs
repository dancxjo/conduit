use super::{FixedScheduler, SchedulerError, StepBack};
use crate::{
    confirmed_delivery_signs, CordEndpoint, CordId, HostedSignLog, RemoteEndpointId, ValueStorage,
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
        confirmed_delivery_signs::retire_confirmed_egress(
            &mut self.signs,
            endpoint,
            cord,
            sequence + 1,
        )
        .map_err(SchedulerError::Sign)
    }
}
