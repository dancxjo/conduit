//! Release the exact unstarted cohort after a failed preparation or an operator stop.
use super::{CommitOutcome, FragmentMemberCohort, Owner};
use std::path::Path;

impl Owner {
    /// Send one Abort for the exact unstarted Play. A definitive response
    /// releases Owner-side carrier custody. Unknown results remain retained.
    pub(in crate::durable_host::owner::controller::startup_member) fn abort_unstarted_fragment_preparation(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
        stop_reason: &'static str,
    ) -> Result<bool, String> {
        if cohort.abort_started {
            return Ok(false);
        }
        let proposal = self
            .session
            .realization()
            .ok_or("member Body proposal is absent")?;
        if proposal.play.is_some()
            || !cohort.play.validate_for(&proposal.plan)
            || cohort.prepared.iter().any(|member| {
                !matches!(member.commit, CommitOutcome::Prepared)
                    || member.receipt.global_play != cohort.play
            })
        {
            return Err("fragment Abort requires the exact unstarted cohort".into());
        }
        let authority = self.host.advertisement();
        let mut next = self.session.clone();
        next.lull(&authority.host_id, &authority.boot_id, None)
            .map_err(super::super::debug)?;
        let mut receipt = serde_json::json!({
            "schema": "conduit.body/member-cohort-execution@1",
            "disposition": "interrupted",
            "global_play": cohort.play(),
            "stop_reason": stop_reason,
            "member_release": "pending",
            "prior_interruption": self.last_execution.as_ref().and_then(|record| record.get("diagnostic")),
        });
        self.retain_execution(root, self.session.clone(), receipt.clone())?;
        let released = match self.abort_fragment_member_cohort(cohort) {
            Ok(()) => {
                receipt["disposition"] = "aborted".into();
                receipt["member_release"] = "released".into();
                true
            }
            Err(error) => {
                receipt["member_release"] = "unknown".into();
                receipt["diagnostic"] = error.into();
                false
            }
        };
        let session = if released { next } else { self.session.clone() };
        self.retain_execution(root, session, receipt)?;
        Ok(released)
    }

    fn abort_fragment_member_cohort(
        &mut self,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<(), String> {
        cohort.abort_started = true;
        let mut first_error = cohort
            .resident
            .as_mut()
            .and_then(|resident| resident.abort(&mut self.host).err());
        if let Some(local) = &mut cohort.local {
            if let Err(error) = local.release_prepared(&mut self.host) {
                first_error.get_or_insert(error);
            }
        }
        cohort.prepared.retain_mut(
            |member| match member.carrier.abort_fragments(&cohort.play) {
                Ok(()) => false,
                Err(error) => {
                    member.commit = CommitOutcome::AbortUnknown;
                    first_error.get_or_insert(error);
                    true
                }
            },
        );
        if let Some((mut carrier, preparation_error)) = cohort.unacknowledged.take() {
            if let Err(error) = carrier.abort_fragments(&cohort.play) {
                cohort.unacknowledged = Some((carrier, preparation_error));
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}
