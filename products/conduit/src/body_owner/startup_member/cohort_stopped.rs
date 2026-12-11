//! Stop an interrupted committed cohort without replaying Drive or Cancel.
use super::*;

impl CohortWorker {
    pub(super) fn progress_interruption(
        &mut self,
        owner: &mut Owner,
        root: &Path,
    ) -> Result<bool, String> {
        if let Some(cleanup) = &mut self.resident_interruption {
            let outcome = self.cohort.advance_resident_interruption(owner, cleanup);
            if let Some(outcome) = outcome {
                self.resident_interruption = None;
                if let Some(mut record) = owner
                    .last_execution
                    .clone()
                    .filter(|record| record["global_play"] == serde_json::json!(self.cohort.play()))
                {
                    record["resident"] = serde_json::json!(self.cohort.resident_receipt());
                    if let Err(error) = outcome {
                        record["resident_cleanup_failure"] = serde_json::json!(error);
                    }
                    let _ = owner.retain_execution(root, owner.session.clone(), record);
                }
            }
        }
        if self.control.stop_requested()
            && !self.stop_recovery_attempted
            && self.resident_interruption.is_none()
            && self.cohort.has_verified_drive_refusal()
        {
            match self.cohort.settle_interrupted_drives(owner) {
                Ok(false) => return Ok(false),
                ready => {
                    // Fence all replays before a Cancel can be sent.
                    self.stop_recovery_attempted = true;
                    let released = ready.and_then(|_| {
                        owner.cancel_committed_fragment_cohort(root, &mut self.cohort, "operator")
                    });
                    if let Err(error) = released {
                        if let Some(mut record) = owner.last_execution.clone().filter(|record| {
                            record["disposition"] == "interrupted"
                                && record["global_play"] == serde_json::json!(self.cohort.play())
                        }) {
                            record["member_stop_failure"] = serde_json::json!(error);
                            record["members"] = serde_json::json!(self.cohort.release_receipts());
                            record["resident"] = serde_json::json!(self.cohort.resident_receipt());
                            owner.retain_execution(root, owner.session.clone(), record)?;
                        }
                    }
                }
            }
        }
        Ok(owner.ensure_execution_retained(root).is_ok()
            && self.resident_interruption.is_none()
            && owner.session.realization().is_none()
            && owner.last_execution.as_ref().is_some_and(|receipt| {
                receipt["schema"] == "conduit.body/member-cohort-execution@1"
                    && matches!(
                        receipt["disposition"].as_str(),
                        Some("aborted-before-commit" | "cancelled")
                    )
                    && receipt["global_play"] == serde_json::json!(self.cohort.play())
            }))
    }
}
