//! Bounded interruption cleanup of the ordinary local resident kernel.
use super::cohort_run::MEMBER_ROUND_INTERVAL;
use super::{cohort_completion::ReleaseOutcome, FragmentMemberCohort, Owner};
#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

pub(in crate::durable_host::owner::controller::startup_member) struct ResidentInterruption {
    next_turn: Instant,
}

impl ResidentInterruption {
    pub(super) fn new(now: Instant) -> Self {
        Self { next_turn: now }
    }

    fn advance(
        &mut self,
        now: Instant,
        deadline: Instant,
        stop: impl FnOnce() -> Result<bool, String>,
    ) -> Option<Result<(), String>> {
        if now < self.next_turn {
            return None;
        }
        match stop() {
            Ok(true) => Some(Ok(())),
            Ok(false) if now < deadline => {
                self.next_turn = (now + MEMBER_ROUND_INTERVAL).min(deadline);
                None
            }
            Ok(false) => Some(Err(
                "resident Stop still has pending work at the cohort deadline".into(),
            )),
            Err(error) => Some(Err(error)),
        }
    }
}

impl FragmentMemberCohort {
    pub(in crate::durable_host::owner::controller::startup_member) fn begin_resident_interruption(
        &self,
    ) -> Option<ResidentInterruption> {
        self.resident
            .as_ref()
            .filter(|resident| resident.release == ReleaseOutcome::Pending)
            .map(|_| ResidentInterruption::new(Instant::now()))
    }

    /// Remote carriers stay fenced. A local refusal leaves its exact custody.
    pub(in crate::durable_host::owner::controller::startup_member) fn advance_resident_interruption(
        &mut self,
        owner: &mut Owner,
        cleanup: &mut ResidentInterruption,
    ) -> Option<Result<(), String>> {
        owner.runtime_patchbay = None;
        owner.patchbay_inspection = false;
        let result = cleanup.advance(Instant::now(), self.run.deadline(), || {
            let resident = self
                .resident
                .as_mut()
                .ok_or("missing interrupted resident custody")?;
            resident.stop_after_interruption(&mut owner.host)
        });
        if result.as_ref().is_some_and(Result::is_err) {
            if let Some(resident) = &mut self.resident {
                resident.release = ReleaseOutcome::Unknown;
            }
        }
        result
    }

    pub(in crate::durable_host::owner::controller::startup_member) fn has_verified_drive_refusal(&self) -> bool {
        self.prepared.iter().any(|member| member.drive.refused())
    }

    pub(in crate::durable_host::owner::controller::startup_member) fn settle_interrupted_drives(
        &mut self,
        owner: &Owner,
    ) -> Result<bool, String> {
        owner.require_committed_fragment_cohort(self)?;
        if Instant::now() >= self.run.deadline() {
            return Err("interrupted cohort reached its original deadline before Stop".into());
        }
        if self.resident.as_ref().is_some_and(|resident| resident.release != ReleaseOutcome::Released) {
            return Err("interrupted resident release is unconfirmed".into());
        }
        let mut settled = true;
        for member in &mut self.prepared {
            settled &= member.drive.settle_for_stop(|| member.carrier.poll_fragment_drive(&member.receipt))?;
        }
        if Instant::now() >= self.run.deadline() {
            return Err("interrupted cohort reached its original deadline before Cancel".into());
        }
        Ok(settled)
    }

    pub(in crate::durable_host::owner::controller::startup_member) fn resident_receipt(
        &self,
    ) -> Option<serde_json::Value> {
        self.resident.as_ref().map(|resident| resident.receipt())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_stop_only_advances_on_bounded_interruption_turns() {
        let now = Instant::now();
        let deadline = now + Duration::from_millis(50);
        let mut cleanup = ResidentInterruption::new(now);
        assert!(cleanup.advance(now, deadline, || Ok(false)).is_none());
        assert!(cleanup
            .advance(now + Duration::from_millis(1), deadline, || panic!(
                "early turn must not stop again"
            ))
            .is_none());
        assert_eq!(
            cleanup.advance(now + MEMBER_ROUND_INTERVAL, deadline, || Ok(true)),
            Some(Ok(()))
        );
    }

    #[test]
    fn deadline_keeps_an_undrained_resident_unconfirmed() {
        let deadline = Instant::now();
        let mut cleanup = ResidentInterruption::new(deadline);
        assert!(cleanup
            .advance(deadline, deadline, || Ok(false))
            .unwrap()
            .unwrap_err()
            .contains("pending work"));
    }
}
