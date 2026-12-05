//! Armed member timer work uses the same finite reactor as local Body execution.
use super::InstalledRemoteFragment;
use crate::installed_std::{deadline_host::InstalledDeadlineHost, PENDING_REQUESTS};
use crate::TimerAdapter;
use conduit_kernel::scheduler::{HostCallCancellation, HostCallRequest};

pub(super) type MemberDeadlines = InstalledDeadlineHost<PENDING_REQUESTS>;

impl InstalledRemoteFragment {
    /// Arm one selected Wait call, while leaving other contracts to their provider.
    pub fn arm_member_deadline(
        &mut self,
        request: HostCallRequest,
        timer: &mut impl TimerAdapter,
    ) -> Result<bool, String> {
        let work = self.host_request_view(request)?;
        if work.contract_id.as_str() != conduit_core::WAIT_HOST_CALL_CONTRACT {
            return Ok(false);
        }
        let duration = conduit_time::decode_tick(work.input)
            .map_err(|error| format!("decode member Wait duration: {error:?}"))?;
        let now = timer
            .monotonic_now_ms()
            .ok_or("admitted member Wait Base is unavailable")?;
        self.deadlines.arm(request, duration, now)?;
        Ok(true)
    }

    /// Complete at most one due Wait without sleeping or consuming future work.
    pub fn poll_member_deadline(&mut self, timer: &mut impl TimerAdapter) -> Result<bool, String> {
        self.deadlines
            .complete_ready(&mut self.scheduler, timer)
            .map_err(Into::into)
    }

    /// Cancel exactly the armed request selected by the original scheduler.
    pub fn cancel_member_deadline(
        &mut self,
        cancellation: HostCallCancellation,
    ) -> Result<bool, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|operation| {
                operation.node == cancellation.node && operation.call == cancellation.call
            })
            .ok_or("member cancellation has no exact operation")?;
        if operation.contract_id.as_str() != conduit_core::WAIT_HOST_CALL_CONTRACT {
            return Ok(false);
        }
        self.deadlines.cancel(cancellation, &mut self.scheduler)?;
        Ok(true)
    }
}
