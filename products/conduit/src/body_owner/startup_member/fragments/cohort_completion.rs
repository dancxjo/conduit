//! Retain the terminal cohort before releasing any original member.
use super::*;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ReleaseOutcome {
    #[serde(rename = "unconfirmed")]
    Pending,
    Released,
    Unknown,
}

impl FragmentMemberCohort {
    pub(in crate::durable_host::owner::controller::startup_member) fn matches_cohort_releases(
        &self,
        recorded: &serde_json::Value,
    ) -> bool {
        !self.prepared.is_empty()
            && recorded["members"].as_array().is_some_and(|members| {
                members.len() == self.prepared.len()
                    && members
                        .iter()
                        .zip(&self.prepared)
                        .all(|(actual, expected)| {
                            expected.release == ReleaseOutcome::Released
                                && actual["release"] == "released"
                                && actual["preparation"] == serde_json::json!(expected.receipt)
                        })
            })
            && match &self.local {
                Some(local) => {
                    local.release == ReleaseOutcome::Released
                        && recorded["owner_fragment"]["release"] == "released"
                        && recorded["owner_fragment"]["preparation"]
                            == serde_json::json!(local.receipt())
                }
                None => recorded["owner_fragment"].is_null(),
            }
            && match &self.resident {
                Some(resident) => {
                    resident.release == ReleaseOutcome::Released
                        && recorded["resident"] == resident.receipt()
                }
                None => recorded["resident"].is_null(),
            }
    }
}

impl Owner {
    pub(super) fn settle_cohort_before_cancel(
        &mut self,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<bool, String> {
        let mut settled = true;
        for member in &mut cohort.prepared {
            if let super::cohort_drive::DriveRound::Waiting(sent_at) = member.drive {
                settled &= member.drive.settle_for_stop(|| {
                    member.carrier.poll_fragment_drive(
                        &member.receipt,
                        sent_at,
                        &mut member.playback,
                    )
                })?;
            }
        }
        if !settled {
            return Ok(false);
        }
        if let Some(resident) = &mut cohort.resident {
            if !resident.stop_after_interruption(&mut self.host)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Resume cleanup after a returned local Drive error or authenticated
    /// member refusal. Unknown outstanding replies still fence cancellation.
    pub(in crate::durable_host::owner::controller::startup_member) fn cancel_after_drive_failure(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<bool, String> {
        if !cohort.can_cancel_after_drive_failure || Instant::now() >= cohort.run.deadline() {
            return Ok(false);
        }
        let Some(receipt) = self.last_execution.clone().filter(|receipt| {
            receipt["schema"] == "conduit.body/member-cohort-execution@1"
                && receipt["disposition"] == "interrupted"
                && receipt["global_play"] == serde_json::json!(cohort.play)
        }) else {
            return Ok(false);
        };

        if !self.settle_cohort_before_cancel(cohort)? {
            return Ok(false);
        }
        self.cancel_committed_fragment_cohort(root, cohort, receipt, "operator")
    }

    pub(super) fn cancel_at_fragment_deadline(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<bool, String> {
        let receipt = serde_json::json!({
            "schema": "conduit.body/member-cohort-execution@1",
            "disposition": "interrupted",
            "global_play": cohort.play,
        });
        self.cancel_committed_fragment_cohort(root, cohort, receipt, "service-deadline")
    }

    fn cancel_committed_fragment_cohort(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
        mut receipt: serde_json::Value,
        stop_reason: &'static str,
    ) -> Result<bool, String> {
        self.require_committed_fragment_cohort(cohort)?;
        self.ensure_execution_retained(root)?;
        super::super::super::state::require_execution_capacity_for(root, 1)?;
        let mut lulled = self.session.clone();
        let authority = self.host.advertisement();
        lulled
            .lull(&authority.host_id, &authority.boot_id, Some(&cohort.play))
            .map_err(super::super::debug)?;

        // An unknown Cancel outcome must not authorize a second attempt.
        cohort.can_cancel_after_drive_failure = false;
        let mut failure = None;
        let deadline = cohort.run.deadline();
        for member in &mut cohort.prepared {
            if Instant::now() >= cohort.run.deadline() {
                failure
                    .get_or_insert_with(|| "member cohort deadline expired during Cancel".into());
                break;
            }
            member.release = match member.carrier.cancel_fragments(&member.receipt, deadline) {
                Ok(()) => ReleaseOutcome::Released,
                Err(error) => {
                    failure.get_or_insert(error);
                    ReleaseOutcome::Unknown
                }
            };
        }
        receipt["members"] = serde_json::json!(cohort
            .prepared
            .iter()
            .map(|member| {
                serde_json::json!({
                    "preparation": member.receipt,
                    "release": member.release,
                    "playback": member.playback,
                })
            })
            .collect::<Vec<_>>());
        if let Some(local) = &mut cohort.local {
            if let Err(error) = local.stop(&mut self.host) {
                failure.get_or_insert(error);
            }
            receipt["owner_fragment"] = serde_json::json!({
                "preparation": local.receipt(),
                "release": local.release,
                "mask": local.mask_receipt(),
                "spoken_turns": local.committed_speech_receipt(),
            });
        }
        if let Some(resident) = &cohort.resident {
            receipt["resident"] = resident.receipt();
        }
        if let Some(error) = failure {
            receipt["member_stop_failure"] = serde_json::json!(error);
            self.retain_execution(root, self.session.clone(), receipt)?;
            return Ok(false);
        }

        receipt["disposition"] = serde_json::json!("cancelled");
        receipt["stop_reason"] = serde_json::json!(stop_reason);
        self.retain_execution(root, lulled, receipt)?;
        Ok(true)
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
        self.retain_execution(
            root,
            self.session.clone(),
            terminal_receipt(cohort, terminal),
        )?;

        if let Some(resident) = &mut cohort.resident {
            resident.finish(&mut self.host)?;
        }
        for member in &mut cohort.prepared {
            member.release = match member.carrier.release_completed_fragments(&member.receipt) {
                Ok(()) => ReleaseOutcome::Released,
                Err(_) => ReleaseOutcome::Unknown,
            };
        }
        if let Some(local) = &mut cohort.local {
            local.release_completed(&mut self.host);
        }
        let receipt = terminal_receipt(cohort, terminal);
        if cohort
            .local
            .as_ref()
            .is_some_and(|local| local.release != ReleaseOutcome::Released)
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
    let members: Vec<_> = cohort
        .prepared
        .iter()
        .map(|member| {
            serde_json::json!({
                "preparation": member.receipt,
                "release": member.release,
                "playback": member.playback,
            })
        })
        .collect();
    serde_json::json!({
        "schema": "conduit.body/member-cohort-execution@1",
        "disposition": "terminal",
        "global_play": cohort.play,
        "progress": terminal,
        "members": members,
        "owner_fragment": cohort.local.as_ref().map(|local| serde_json::json!({
            "preparation": local.receipt(),
            "release": local.release,
            "mask": local.mask_receipt(),
            "spoken_turns": local.committed_speech_receipt(),
        })),
        "resident": cohort.resident.as_ref().map(ResidentParticipant::receipt),
    })
}
