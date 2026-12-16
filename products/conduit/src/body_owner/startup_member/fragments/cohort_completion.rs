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
        })),
        "resident": cohort.resident.as_ref().map(ResidentParticipant::receipt),
    })
}
