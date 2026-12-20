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
    pub(in crate::durable_host::owner::controller::startup_member) fn matches_member_releases(
        &self,
        recorded: &serde_json::Value,
    ) -> bool {
        !self.prepared.is_empty()
            && recorded.as_array().is_some_and(|members| {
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
    }
}

impl Owner {
    /// Resume cleanup only when the original synchronous Drive returned a refusal.
    pub(in crate::durable_host::owner::controller::startup_member) fn cancel_after_drive_refusal(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<bool, String> {
        if !cohort.drive_refused || Instant::now() >= cohort.run.deadline() {
            return Ok(false);
        }
        let Some(receipt) = self.last_execution.clone().filter(|receipt| {
            receipt["schema"] == "conduit.body/member-cohort-execution@1"
                && receipt["disposition"] == "interrupted"
                && receipt["global_play"] == serde_json::json!(cohort.play)
        }) else {
            return Ok(false);
        };

        self.cancel_committed_fragment_cohort(root, cohort, receipt, "operator")
    }

    pub(super) fn stop_prepared_fragment_cohort(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
        reason: &'static str,
    ) -> Result<(), String> {
        self.ensure_execution_retained(root)?;
        super::super::super::state::require_execution_capacity_for(root, 1)?;
        let authority = self.host.advertisement();
        let mut lulled = self.session.clone();
        lulled
            .lull(&authority.host_id, &authority.boot_id, None)
            .map_err(super::super::debug)?;
        self.abort_fragment_member_cohort(cohort)?;
        let receipt = serde_json::json!({
            "schema": "conduit.body/member-cohort-execution@1",
            "disposition": "aborted-before-start",
            "stop_reason": reason,
            "proposed_play": cohort.play,
            "owner_fragment": owner_fragment_receipt(cohort),
        });
        self.retain_execution(root, lulled, receipt)?;
        cohort.mark_interactions_terminal();
        Ok(())
    }

    pub(super) fn stop_committed_fragment_cohort(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
        reason: &'static str,
    ) -> Result<bool, String> {
        let receipt = serde_json::json!({
            "schema": "conduit.body/member-cohort-execution@1",
            "disposition": "interrupted",
            "global_play": cohort.play,
        });
        self.cancel_committed_fragment_cohort(root, cohort, receipt, reason)
    }

    fn cancel_committed_fragment_cohort(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
        mut receipt: serde_json::Value,
        stop_reason: &'static str,
    ) -> Result<bool, String> {
        let phase = std::time::Instant::now();
        self.require_committed_fragment_cohort(cohort)?;
        self.ensure_execution_retained(root)?;
        super::super::super::state::require_execution_capacity_for(root, 1)?;
        let mut lulled = self.session.clone();
        let authority = self.host.advertisement();
        lulled
            .lull(&authority.host_id, &authority.boot_id, Some(&cohort.play))
            .map_err(super::super::debug)?;

        eprintln!(
            "rehearsal renewal phase=stop-prepare elapsed_us={}",
            phase.elapsed().as_micros()
        );
        let phase = std::time::Instant::now();
        // An unknown Cancel outcome must not authorize a second attempt.
        cohort.drive_refused = false;
        let playback = cohort.observe_mask_playback();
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
        eprintln!(
            "rehearsal renewal phase=stop-member-release elapsed_us={}",
            phase.elapsed().as_micros()
        );
        let phase = std::time::Instant::now();
        if let Some(local) = cohort.local.as_mut() {
            match local.stop(&mut self.host) {
                Ok(()) => {
                    if let Some(turn) = cohort.spoken_turn.as_mut() {
                        if let Err(error) = turn.acknowledge_stopped_output() {
                            receipt["spoken_stop_receipt_failure"] = serde_json::json!(error);
                        }
                    }
                }
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        eprintln!(
            "rehearsal renewal phase=stop-local-release elapsed_us={}",
            phase.elapsed().as_micros()
        );
        let phase = std::time::Instant::now();
        receipt["owner_fragment"] = owner_fragment_receipt(cohort);
        receipt["mask"] = serde_json::json!(cohort.mask_receipt());
        receipt["mask_observation_failure"] = serde_json::json!(playback.err());
        receipt["members"] = serde_json::json!(cohort
            .prepared
            .iter()
            .map(|member| {
                serde_json::json!({"preparation": member.receipt, "release": member.release})
            })
            .collect::<Vec<_>>());
        if let Some(error) = failure {
            receipt["member_stop_failure"] = serde_json::json!(error);
            self.retain_execution(root, self.session.clone(), receipt)?;
            return Ok(false);
        }

        receipt["disposition"] = serde_json::json!("cancelled");
        receipt["stop_reason"] = serde_json::json!(stop_reason);
        eprintln!(
            "rehearsal renewal phase=stop-assemble-receipt elapsed_us={}",
            phase.elapsed().as_micros()
        );
        let phase = std::time::Instant::now();
        self.retain_execution(root, lulled, receipt)?;
        eprintln!(
            "rehearsal renewal phase=stop-persist-release elapsed_us={}",
            phase.elapsed().as_micros()
        );
        cohort.mark_interactions_terminal();
        self.retire_cohort_interaction_faces(&cohort.play)?;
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
        cohort.observe_mask_playback()?;
        self.retain_execution(
            root,
            self.session.clone(),
            terminal_receipt(cohort, terminal),
        )?;

        for member in &mut cohort.prepared {
            member.release = match member.carrier.release_completed_fragments(&member.receipt) {
                Ok(()) => ReleaseOutcome::Released,
                Err(_) => ReleaseOutcome::Unknown,
            };
        }
        if let Some(local) = cohort.local.as_mut() {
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
        cohort.mark_interactions_terminal();
        self.retire_cohort_interaction_faces(&cohort.play)?;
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
            })
        })
        .collect();
    serde_json::json!({
        "schema": "conduit.body/member-cohort-execution@1",
        "disposition": "terminal",
        "global_play": cohort.play,
        "progress": terminal,
        "members": members,
        "owner_fragment": owner_fragment_receipt(cohort),
        "mask": cohort.mask.as_ref().and_then(|mask| mask.receipt()),
    })
}

fn owner_fragment_receipt(cohort: &FragmentMemberCohort) -> serde_json::Value {
    serde_json::json!(cohort.local.as_ref().map(|local| serde_json::json!({
        "preparation": local.receipt(),
        "release": local.release,
    })))
}
