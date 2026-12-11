//! Original owner custody of Prepared receipts and the durable Started cut.
#![allow(dead_code)] // Wired when installed owner planning selects the multi-host path.

use super::{carrier::Carrier, Owner, StartupMemberSelection};
use crate::durable_host_control::startup_member::FragmentRunProgress;
use conduit_body::{BodyPlayIdentity, PreparedBodyFragment};
use conduit_std_host::MemberFragmentPreparationReceipt;

#[path = "fragments/cohort_completion.rs"]
mod cohort_completion;
#[path = "fragments/cohort_cords.rs"]
mod cohort_cords;
#[path = "fragments/cohort_drive.rs"]
mod cohort_drive;
#[path = "fragments/cohort_interruption.rs"]
mod cohort_interruption;
use cohort_drive::DriveRound;
pub(super) use cohort_interruption::ResidentInterruption;
#[path = "fragments/local_participant.rs"]
mod local_participant;
use local_participant::LocalParticipant;
#[path = "fragments/resident_participant.rs"]
mod resident_participant;
use resident_participant::{prepare_mixed_owner, release_unstarted_owner, ResidentParticipant};
#[path = "fragments/cohort_run.rs"]
mod cohort_run;
pub(super) use cohort_run::FragmentCohortRunTurn;
use std::{collections::BTreeSet, path::Path};

enum CommitOutcome {
    Prepared,
    Acknowledged,
    Unknown,
    AbortUnknown,
}

pub(super) struct PreparedFragmentMember {
    selection: StartupMemberSelection,
    carrier: Box<Carrier>,
    receipt: MemberFragmentPreparationReceipt,
    commit: CommitOutcome,
    release: cohort_completion::ReleaseOutcome,
    drive: DriveRound,
}

impl PreparedFragmentMember {
    pub(super) fn prepare(
        owner: &Owner,
        selection: &StartupMemberSelection,
        carrier: &mut Option<Box<Carrier>>,
        play: &BodyPlayIdentity,
    ) -> Result<Self, String> {
        let proposal = owner
            .session
            .realization()
            .ok_or("member Body proposal is absent")?;
        owner.require_current_native_member(&selection.member)?;
        let receipt = carrier
            .as_mut()
            .ok_or("member startup carrier is absent")?
            .prepare_fragments(
                &proposal.wake,
                &proposal.plan,
                play,
                &selection.member.host_advertisement,
            )?;
        Ok(Self {
            selection: selection.clone(),
            carrier: carrier.take().expect("prepared carrier was retained"),
            receipt,
            commit: CommitOutcome::Prepared,
            release: cohort_completion::ReleaseOutcome::Pending,
            drive: DriveRound::Ready,
        })
    }
}

/// A failed preparation response retains the exact carrier because the
/// member may already own its prepared fragments.
pub(super) struct FragmentMemberCohort {
    play: BodyPlayIdentity,
    abort_started: bool,
    terminal_round: Option<FragmentRunProgress>,
    last_observed_progress: Option<FragmentRunProgress>,
    run: cohort_run::FragmentRun,
    prepared: Vec<PreparedFragmentMember>,
    local: Option<LocalParticipant>,
    resident: Option<ResidentParticipant>,
    unacknowledged: Option<(Box<Carrier>, String)>,
}

impl FragmentMemberCohort {
    pub(super) fn play(&self) -> &BodyPlayIdentity {
        &self.play
    }

    pub(super) fn last_observed_progress(&self) -> Option<FragmentRunProgress> {
        self.last_observed_progress
    }

    pub(super) fn preparation_refusal(&self) -> Option<&str> {
        self.unacknowledged
            .as_ref()
            .map(|(_, refusal)| refusal.as_str())
    }
}

impl Owner {
    /// Authenticate every selected member before sending any Prepare and
    /// retain partial custody even when a Prepare reply cannot be verified.
    pub(super) fn prepare_fragment_member_cohort(
        &mut self,
        members: &[&StartupMemberSelection],
        maximum_millis: u64,
        sources: &[crate::durable_host::owner::retained_source::RetainedPlotSource],
    ) -> Result<FragmentMemberCohort, String> {
        let proposal = self
            .session
            .realization()
            .ok_or("member Body proposal is absent")?;
        let owner = self.host.advertisement();
        let include_owner = proposal
            .plan
            .plots
            .iter()
            .map(|plot| &plot.plan)
            .chain(
                proposal
                    .plan
                    .mask_topologies
                    .iter()
                    .flat_map(|topology| &topology.chains)
                    .map(|chain| &chain.plan),
            )
            .flat_map(|partition| &partition.fragments)
            .any(|fragment| fragment.host_id == owner.host_id);
        if self.host.is_playing()
            || proposal.play.is_some()
            || members.len() + usize::from(include_owner) < 2
        {
            return Err(
                "fragment cohort requires an idle Owner and multiple current members".into(),
            );
        }
        let play = self
            .host
            .prospective_body_play(&proposal.wake, &proposal.plan)?;
        if !(1..=super::super::continuing::MAXIMUM_SERVICE_RUN_MILLIS).contains(&maximum_millis) {
            return Err("fragment cohort requires a finite service deadline".into());
        }
        let run = cohort_run::FragmentRun::new(maximum_millis)?;
        let expires_at_millis = crate::durable_host::current_time_millis()?
            .checked_add(maximum_millis)
            .ok_or("owner fragment deadline overflow")?;
        let mut hosts = BTreeSet::new();
        let mut has_residents = false;
        let mut covered = 0;
        let mut total = 0;
        if include_owner {
            let host = self.host.advertisement();
            hosts.insert(&host.host_id);
            let scope =
                PreparedBodyFragment::prepare_for_host(&proposal.wake, &proposal.plan, &play, host)
                    .map_err(|_| "fragment cohort has no exact owner assignment")?;
            has_residents = self.host.image_identity().is_some()
                && proposal.plan.body_time_requirement.is_none()
                && scope.single_fragment_residents().next().is_some();
            covered += scope.local_fragments().count();
            total = scope.body_fragment_count();
        }
        for selection in members {
            let current = &selection.member.host_advertisement;
            if !hosts.insert(&current.host_id) {
                return Err("fragment cohort repeats a selected Host".into());
            }
            let scope = PreparedBodyFragment::prepare_for_host(
                &proposal.wake,
                &proposal.plan,
                &play,
                current,
            )
            .map_err(|_| "fragment cohort has no exact current member assignment")?;
            covered += scope.local_fragments().count();
            total = scope.body_fragment_count();
        }
        if covered != total {
            return Err("fragment cohort does not cover the exact Body assignment".into());
        }
        // Fixed owner buffers must be admitted before local kernels. The initial
        // observation is scratch space reused by sequential handshakes.
        let mut observation = self.host.prepare_startup_member_host_observation()?;
        let workspaces = members
            .iter()
            .map(|_| self.host.prepare_startup_member_control_workspace())
            .collect::<Result<Vec<_>, _>>()?;
        let mut carriers = Vec::with_capacity(members.len());
        let (play, mut local, mut resident) = if has_residents {
            let (play, local, resident) = prepare_mixed_owner(
                &mut self.host,
                &proposal.wake,
                &proposal.plan,
                expires_at_millis,
                sources,
            )?;
            (play, local, Some(resident))
        } else if include_owner {
            let local = LocalParticipant::prepare(
                &mut self.host,
                &proposal.wake,
                &proposal.plan,
                maximum_millis,
            )?;
            (local.receipt().global_play.clone(), Some(local), None)
        } else {
            (play, None, None)
        };
        // Local preparation can outlast the initial authenticated transport read.
        // Complete each member handshake before opening the next connection.
        let authenticate =
            members
                .iter()
                .zip(workspaces)
                .try_for_each(|(&selection, workspace)| {
                    let mut carrier =
                        Carrier::connect_prepared(self, selection, workspace, &mut observation)?;
                    carrier.authenticate(
                        self,
                        selection,
                        &proposal.wake,
                        &proposal.plan,
                        &play,
                        maximum_millis,
                        conduit_std_host::body_execution::STARTUP_COHORT_ROUND_MILLIS,
                    )?;
                    carriers.push((selection, carrier));
                    Ok::<(), String>(())
                });
        drop(observation);
        if let Err(error) = authenticate {
            let cleanup =
                release_unstarted_owner(&mut self.host, local.as_mut(), resident.as_mut());
            cleanup?;
            return Err(error);
        }
        let mut cohort = FragmentMemberCohort {
            play: play.clone(),
            abort_started: false,
            terminal_round: None,
            last_observed_progress: None,
            run,
            prepared: Vec::with_capacity(members.len()),
            local,
            resident,
            unacknowledged: None,
        };
        for (selection, carrier) in carriers {
            let mut carrier = Some(carrier);
            match PreparedFragmentMember::prepare(self, selection, &mut carrier, &play) {
                Ok(prepared) => cohort.prepared.push(prepared),
                Err(refusal) => {
                    cohort.unacknowledged = Some((
                        carrier.expect("an unacknowledged carrier is retained"),
                        refusal,
                    ));
                    break;
                }
            }
        }
        Ok(cohort)
    }

    pub(super) fn commit_fragment_member_cohort(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<(), String> {
        if cohort.abort_started {
            return Err("aborted fragment cohort cannot commit".into());
        }
        if let Some(refusal) = cohort.preparation_refusal() {
            return Err(format!("member Prepare outcome is unknown: {refusal}"));
        }
        self.commit_prepared_fragment_members(
            root,
            &mut cohort.prepared,
            cohort.local.as_mut(),
            cohort.resident.as_mut(),
        )?;
        self.publish_owner_cohort_conversation_context()?;
        if let Some(resident) = &cohort.resident {
            resident.publish_patchbay(self);
        }
        Ok(())
    }

    /// Advance one turn after every original member acknowledged Commit.
    pub(super) fn advance_fragment_cohort_cords(
        &self,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<bool, String> {
        self.require_committed_fragment_cohort(cohort)?;
        let mut ready = match &mut cohort.local {
            Some(local) => local.advance_cords()?,
            None => true,
        };
        for member in &mut cohort.prepared {
            ready &= member.carrier.advance_fragment_cords(&member.receipt)?;
        }
        Ok(ready)
    }

    /// Drive one round across the original committed cohort. Structural
    /// kernel drain does not establish retained terminal or release custody.
    pub(super) fn drive_fragment_cohort(
        &mut self,
        cohort: &mut FragmentMemberCohort,
        control: &conduit_std_host::RunControl,
    ) -> Result<FragmentRunProgress, String> {
        cohort.terminal_round = None;
        self.require_committed_fragment_cohort(cohort)?;
        let host =
            (cohort.local.is_some() || cohort.resident.is_some()).then(|| self.host.current_mut());
        let result = cohort.drive_exact_round(host, control)?;
        if let Some(resident) = &cohort.resident {
            resident.publish_faces(self)?;
        }
        cohort.last_observed_progress = Some(result);
        if result.kernels_drained && result.cords_terminal && !result.pressured {
            cohort.terminal_round = Some(result);
        }
        Ok(result)
    }

    fn require_committed_fragment_cohort(
        &self,
        cohort: &FragmentMemberCohort,
    ) -> Result<(), String> {
        if cohort.abort_started
            || cohort.unacknowledged.is_some()
            || cohort.prepared.is_empty()
            || self
                .session
                .realization()
                .and_then(|scope| scope.play.as_ref())
                != Some(&cohort.play)
            || cohort.prepared.iter().any(|member| {
                !matches!(member.commit, CommitOutcome::Acknowledged)
                    || member.release != cohort_completion::ReleaseOutcome::Pending
            })
        {
            return Err("fragment turn requires the retained committed cohort".into());
        }
        for member in &cohort.prepared {
            self.require_current_native_member(&member.selection.member)?;
        }
        Ok(())
    }

    /// Send one Abort for the exact unstarted Play. A definitive response
    /// releases Owner-side carrier custody. Unknown results remain retained.
    pub(super) fn abort_fragment_member_cohort(
        &mut self,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<(), String> {
        let proposal = self
            .session
            .realization()
            .ok_or("member Body proposal is absent")?;
        if cohort.abort_started
            || proposal.play.is_some()
            || !cohort.play.validate_for(&proposal.plan)
            || cohort.prepared.iter().any(|member| {
                !matches!(member.commit, CommitOutcome::Prepared)
                    || member.receipt.global_play != cohort.play
            })
        {
            return Err("fragment Abort requires the exact unstarted cohort".into());
        }
        cohort.abort_started = true;
        let mut first_error = release_unstarted_owner(
            &mut self.host,
            cohort.local.as_mut(),
            cohort.resident.as_mut(),
        )
        .err();
        for member in &mut cohort.prepared {
            member.release = match member.carrier.abort_fragments(&cohort.play) {
                Ok(()) => cohort_completion::ReleaseOutcome::Released,
                Err(error) => {
                    member.commit = CommitOutcome::AbortUnknown;
                    first_error.get_or_insert(error);
                    cohort_completion::ReleaseOutcome::Unknown
                }
            };
        }
        if let Some((mut carrier, preparation_error)) = cohort.unacknowledged.take() {
            if let Err(error) = carrier.abort_fragments(&cohort.play) {
                cohort.unacknowledged = Some((carrier, preparation_error));
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Commit only after every authenticated assignment is accounted for and
    /// Started is durably retained. The caller keeps custody of every carrier
    /// and receipt across an uncertain send or response.
    fn commit_prepared_fragment_members(
        &mut self,
        root: &Path,
        members: &mut [PreparedFragmentMember],
        mut local: Option<&mut LocalParticipant>,
        mut resident: Option<&mut ResidentParticipant>,
    ) -> Result<(), String> {
        if self.host.is_playing() {
            return Err("member fragment Commit requires original owner Host custody".into());
        }
        for member in members.iter() {
            self.require_current_native_member(&member.selection.member)?;
        }
        let proposal = self
            .session
            .realization()
            .ok_or("member Body proposal is absent")?;
        if proposal.play.is_some() {
            return Err("member fragment Started was already retained".into());
        }
        if let Some(local) = &local {
            local.confirm_cords()?;
        }
        let mut preparations: Vec<_> = members
            .iter()
            .map(|member| (&member.selection.member.host_advertisement, &member.receipt))
            .collect();
        let owner_advertisement = self.host.advertisement().clone();
        if let Some(local) = &local {
            preparations.push((&owner_advertisement, local.receipt()));
        }
        let (play, wake) = self.host.acknowledge_fragment_and_resident_preparations(
            &proposal.wake,
            &proposal.plan,
            &preparations,
            resident.as_ref().map(|resident| &resident.prepared),
        )?;

        let mut projected = self.session.clone();
        let authority = self.host.advertisement();
        projected
            .started(
                &authority.host_id,
                &authority.boot_id,
                play.clone(),
                wake.clone(),
            )
            .map_err(super::debug)?;
        // Refuse an oversized Commit while all members still hold preparations.
        encode_all(members, projected.evidence())?;
        for member in members.iter_mut() {
            member.carrier.confirm_fragment_cords(&member.receipt)?;
        }
        super::super::continuing::startup::retain_acknowledgment(self, root, play, wake)?;

        if local.is_some() || resident.is_some() {
            let proposal = self
                .session
                .realization()
                .ok_or("missing committed owner proposal")?;
            let play = proposal.play.as_ref().ok_or("missing retained Body Play")?;
            let startup = conduit_std_host::body_execution::CommittedBodyStartup::from_retained(
                self.session.evidence(),
                &proposal.plan,
                play,
            )?;
            if let Some(local) = &mut local {
                local.commit(&self.host, &proposal.plan, &startup)?;
            }
            if let Some(resident) = &mut resident {
                resident.commit(&startup)?;
            }
        }
        let lengths = encode_all(members, self.session.evidence())?;
        let mut first_error = None;
        for (member, length) in members.iter_mut().zip(lengths) {
            match member
                .carrier
                .commit_fragments_encoded(&member.receipt, length)
            {
                Ok(()) => member.commit = CommitOutcome::Acknowledged,
                Err(error) => {
                    member.commit = CommitOutcome::Unknown;
                    first_error.get_or_insert(error);
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

fn encode_all(
    members: &[PreparedFragmentMember],
    biography: &conduit_body::BodyBiographyEvidence,
) -> Result<Vec<usize>, String> {
    members
        .iter()
        .map(|member| {
            let (workspace, session_id) = member.carrier.commit_workspace();
            Carrier::encode_fragment_commit(&workspace, session_id, &member.receipt, biography)
        })
        .collect()
}
