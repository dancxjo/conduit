//! Exclusive controller ownership prevents manual mailbox commands interleaving.
use super::controller::RegionController;
use super::*;

pub struct RegionExecution<'host> {
    service: InitializedRegionService<'host>,
    controller: RegionController,
}
impl<'host> InitializedRegionService<'host> {
    /// Moves the admitted controller into exclusive execution. A service already
    /// activated through the manual API cannot be adopted with unknown replies.
    pub fn into_execution(mut self) -> Result<RegionExecution<'host>, String> {
        self.advertisement()?;
        if self.active_play.is_some() {
            return Err("manual region Play is already active".into());
        }
        let controller = self.controller.take().ok_or("no prepared region Plan")?;
        self.start()?;
        Ok(RegionExecution {
            service: self,
            controller,
        })
    }
}
impl RegionExecution<'_> {
    pub fn active_play(&self) -> &conduit_core::ActivePlayIdentity {
        self.service
            .active_play()
            .expect("execution owns an active Play")
    }
    /// Managed controller backing, additional to initialized Base mailboxes and
    /// per-worker receipts; excludes allocator bookkeeping and thread overhead.
    pub fn controller_backing_bytes(&self) -> usize {
        self.controller.backing_bytes()
    }
    /// Last complete sweep; remains unchanged while the next sweep is pending.
    pub fn round_state(&self) -> Option<RegionRoundState> {
        self.controller.round_state()
    }
    pub fn advance(&mut self) -> Result<RegionAdvance, RegionWorkerError> {
        self.controller
            .advance(&mut self.service.workers[..self.service.prepared_count])
    }
    pub(in super::super) fn receiver(&mut self) -> &mut worker::InitializedRegionWorker {
        &mut self.service.workers[0]
    }
    pub fn shutdown(self) -> RegionServiceRetirement {
        let failure = self.controller.failure();
        let last_round = self.controller.round_state();
        let mut retirement = self.service.shutdown();
        retirement.controller_error = failure;
        retirement.last_round = last_round;
        retirement
    }
}
