//! Retain the terminal cohort before releasing any original member.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ReleaseOutcome {
    #[serde(rename = "unconfirmed")]
    Pending,
    Released,
    Unknown,
}

impl Owner {
    pub(in super::super) fn cancel_committed_fragment_cohort(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
        stop_reason: &str,
    ) -> Result<(), String> {
        self.require_committed_fragment_cohort(cohort)?;
        self.ensure_execution_retained(root)?;
        super::super::super::state::require_execution_capacity_for(root, 1)?;
        let mut first_error = cohort
            .local
            .as_mut()
            .and_then(|local| local.stop(&mut self.host).err());
        if let Some(resident) = &mut cohort.resident {
            if let Err(error) = resident.finish(&mut self.host) {
                first_error.get_or_insert(error);
            }
            self.runtime_patchbay = None;
            self.patchbay_inspection = false;
        }
        for member in &mut cohort.prepared {
            member.release = match member.carrier.cancel_fragments(&member.receipt) {
                Ok(()) => ReleaseOutcome::Released,
                Err(error) => {
                    first_error.get_or_insert(error);
                    ReleaseOutcome::Unknown
                }
            };
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        let authority = self.host.advertisement();
        let mut next = self.session.clone();
        next.lull(&authority.host_id, &authority.boot_id, Some(&cohort.play))
            .map_err(super::super::debug)?;
        self.retain_execution(
            root,
            next,
            serde_json::json!({
                "schema": "conduit.body/member-cohort-execution@1",
                "disposition": "cancelled",
                "stop_reason": stop_reason,
                "last_observed_progress": cohort.last_observed_progress(),
                "global_play": cohort.play(),
                "members": cohort.release_receipts(),
                "resident": cohort.resident.as_ref().map(ResidentParticipant::receipt),
            }),
        )
    }

    pub(in crate::durable_host::owner::controller::startup_member) fn finish_fragment_cohort(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<bool, String> {
        self.require_committed_fragment_cohort(cohort)?;
        let terminal = cohort
            .terminal_round
            .ok_or("member cohort has no authenticated terminal round")?;
        self.ensure_execution_retained(root)?;
        super::super::super::state::require_execution_capacity_for(root, 2)?;
        if let Some(local) = &mut cohort.local {
            local.snapshot_terminal_playback();
        }
        self.retain_execution(
            root,
            self.session.clone(),
            terminal_receipt(cohort, terminal),
        )?;

        if let Some(local) = &mut cohort.local {
            local.release_completed(&mut self.host);
        }
        if let Some(resident) = &mut cohort.resident {
            let _ = resident.finish(&mut self.host);
            self.runtime_patchbay = None;
            self.patchbay_inspection = false;
        }
        for member in &mut cohort.prepared {
            member.release = match member.carrier.release_completed_fragments(&member.receipt) {
                Ok(()) => ReleaseOutcome::Released,
                Err(_) => ReleaseOutcome::Unknown,
            };
        }
        let receipt = terminal_receipt(cohort, terminal);
        if cohort
            .local
            .as_ref()
            .is_some_and(|local| local.release != ReleaseOutcome::Released)
            || cohort
                .resident
                .as_ref()
                .is_some_and(|resident| resident.release != ReleaseOutcome::Released)
            || cohort
                .prepared
                .iter()
                .any(|member| member.release != ReleaseOutcome::Released)
        {
            self.retain_execution(root, self.session.clone(), receipt)?;
            return Ok(false);
        }

        let authority = self.host.advertisement();
        let mut next = self.session.clone();
        next.lull(&authority.host_id, &authority.boot_id, Some(&cohort.play))
            .map_err(super::super::debug)?;
        if let Err(error) = super::super::super::state::retain_session(
            root,
            &mut next,
            Some(&receipt),
            self.admissions.as_ref(),
            None,
            None,
        ) {
            self.last_execution = Some(receipt);
            return Err(error);
        }
        self.session = next;
        self.last_execution = Some(receipt);
        Ok(true)
    }
}

fn terminal_receipt(
    cohort: &FragmentMemberCohort,
    terminal: FragmentRunProgress,
) -> serde_json::Value {
    serde_json::json!({
        "schema": "conduit.body/member-cohort-execution@1",
        "disposition": "terminal",
        "global_play": cohort.play,
        "progress": terminal,
        "members": cohort.release_receipts(),
        "resident": cohort.resident.as_ref().map(ResidentParticipant::receipt),
    })
}

impl FragmentMemberCohort {
    pub(in crate::durable_host::owner::controller::startup_member) fn release_receipts(
        &self,
    ) -> Vec<serde_json::Value> {
        let mut members: Vec<_> = self
            .prepared
            .iter()
            .map(|member| {
                serde_json::json!({
                    "preparation": member.receipt,
                    "release": member.release,
                })
            })
            .collect();
        if let Some(local) = &self.local {
            let mut owner =
                serde_json::json!({"preparation": local.receipt(), "release": local.release});
            if !local.terminal_playback().is_empty() {
                owner["playback"] = serde_json::json!(local.terminal_playback());
            }
            members.push(owner);
        }
        members
    }
}
