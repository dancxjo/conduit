//! Original owner custody of Prepared receipts and the durable Started cut.
#![allow(dead_code)] // Wired when installed owner planning selects the multi-host path.

use super::{carrier::Carrier, Owner, StartupMemberSelection};
use crate::durable_host_control::startup_member::FragmentRunProgress;
use conduit_body::{BodyPlayIdentity, PreparedBodyFragment};
use conduit_std_host::MemberFragmentPreparationReceipt;

#[path = "fragments/chat_face.rs"]
mod chat_face;
#[path = "fragments/cohort_completion.rs"]
mod cohort_completion;
#[path = "fragments/cohort_cords.rs"]
mod cohort_cords;
#[path = "fragments/cohort_run.rs"]
mod cohort_run;
#[path = "fragments/committed_turn.rs"]
mod committed_turn;
#[path = "fragments/local_participant.rs"]
mod local_participant;
#[path = "fragments/mask_boundary.rs"]
mod mask_boundary;
#[path = "fragments/reading_output.rs"]
mod reading_output;
pub(super) use cohort_run::FragmentCohortRunTurn;
use local_participant::LocalParticipant;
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
        })
    }
}

/// A failed preparation response retains the exact carrier because the
/// member may already own its prepared fragments.
pub(super) struct FragmentMemberCohort {
    play: BodyPlayIdentity,
    abort_started: bool,
    terminal_round: Option<FragmentRunProgress>,
    drive_refused: bool,
    run: cohort_run::FragmentRun,
    prepared: Vec<PreparedFragmentMember>,
    local: Option<LocalParticipant>,
    chat_face: Option<chat_face::CohortChatFace>,
    spoken_turn: Option<committed_turn::CommittedTurn>,
    mask: Option<mask_boundary::MaskBoundary>,
    unacknowledged: Option<(Box<Carrier>, String)>,
}

impl FragmentMemberCohort {
    pub(super) fn play(&self) -> &BodyPlayIdentity {
        &self.play
    }

    pub(super) fn observe_mask_playback(&mut self) -> Result<Option<serde_json::Value>, String> {
        let Some(mask) = self.mask.as_mut() else {
            return Ok(None);
        };
        if let Some(local) = self.local.as_ref() {
            local.observe_mask_playback(mask)?;
        }
        Ok(mask.receipt())
    }

    pub(super) fn mask_receipt(&self) -> Option<serde_json::Value> {
        let mut receipt = self.mask.as_ref().and_then(|mask| mask.receipt());
        if let Some(turn) = &self.spoken_turn {
            turn.append_receipts(&mut receipt);
        }
        receipt
    }

    pub(super) fn matches_retained_stop(&self, receipt: &serde_json::Value) -> bool {
        if receipt["schema"] != "conduit.body/member-cohort-execution@1" {
            return false;
        }
        let play = serde_json::json!(self.play);
        match receipt["disposition"].as_str() {
            Some("aborted-before-start") => self.abort_started && receipt["proposed_play"] == play,
            Some("terminal" | "cancelled") => receipt["global_play"] == play,
            _ => false,
        }
    }

    pub(super) fn mark_chat_terminal(&self) {
        if let Some(chat) = self.chat_face.as_ref().and_then(|chat| chat.receipts()) {
            chat.mark_cohort_terminal();
        }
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
        control: &conduit_std_host::RunControl,
        admitted_masks: Vec<conduit_face::PlannedMaskPlot>,
    ) -> Result<FragmentMemberCohort, String> {
        let proposal = self
            .session
            .realization()
            .ok_or("member Body proposal is absent")?;
        if self.host.is_playing() || proposal.play.is_some() || members.is_empty() {
            return Err(
                "fragment cohort requires an idle Owner and at least one current member".into(),
            );
        }
        let play = self
            .host
            .prospective_body_play(&proposal.wake, &proposal.plan)?;
        if !(1..=super::super::continuing::MAXIMUM_SERVICE_RUN_MILLIS).contains(&maximum_millis) {
            return Err("fragment cohort requires a finite service deadline".into());
        }
        let run = cohort_run::FragmentRun::new(maximum_millis)?;
        let mut hosts = BTreeSet::new();
        let mut covered = 0;
        let mut total = 0;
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
        let owner_scope = PreparedBodyFragment::prepare_for_host(
            &proposal.wake,
            &proposal.plan,
            &play,
            self.host.advertisement(),
        )
        .ok();
        let owner_fragments = owner_scope
            .as_ref()
            .map_or(0, |scope| scope.local_fragments().count());
        if (owner_fragments == 0 && members.len() < 2) || covered + owner_fragments != total {
            return Err("fragment cohort does not cover the exact Body assignment".into());
        }
        let mut carriers = Vec::with_capacity(members.len());
        for &selection in members {
            carriers.push((selection, Carrier::connect(self, selection)?));
        }
        let expires = crate::durable_host::current_time_millis()?
            .checked_add(maximum_millis)
            .ok_or("owner fragment deadline overflow")?;
        let play = if owner_fragments == 0 {
            play
        } else {
            self.host
                .prospective_owner_fragment_play(&proposal.wake, &proposal.plan)?
        };
        // All carriers are funded and authenticated before any participant prepares.
        for (selection, carrier) in &mut carriers {
            carrier.begin_authentication(
                self,
                selection,
                &proposal.wake,
                &proposal.plan,
                &play,
                maximum_millis,
            )?;
        }
        for (selection, carrier) in &mut carriers {
            carrier.finish_authentication(self, selection, &play, maximum_millis)?;
        }
        let chat_face = chat_face::CohortChatFace::prepare(
            &proposal.plan,
            &play,
            self.host.advertisement(),
            control,
        )?;
        let spoken_turn = committed_turn::CommittedTurn::prepare(
            &proposal.plan,
            &self.host,
            &self.session.evidence().friendly_name,
        )?;
        let mut mask = mask_boundary::MaskBoundary::prepare(
            &proposal.plan,
            self.host.advertisement(),
            admitted_masks,
        )?;
        let local = if owner_fragments == 0 {
            None
        } else {
            let mut prepared = self.host.prepare_owner_fragments(
                &proposal.wake,
                &proposal.plan,
                &mut conduit_std_host::ThreadTimer,
            )?;
            if let Some(mask) = mask.as_mut() {
                if let Err(error) = mask.bind_prepared_standing(&mut prepared) {
                    self.host
                        .release_member_fragment_preparation(&mut prepared)?;
                    return Err(error);
                }
            }
            Some(LocalParticipant::from_prepared(prepared, expires))
        };
        let mut cohort = FragmentMemberCohort {
            play: play.clone(),
            abort_started: false,
            terminal_round: None,
            drive_refused: false,
            run,
            prepared: Vec::with_capacity(members.len()),
            unacknowledged: None,
            local,
            chat_face,
            spoken_turn,
            mask,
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
        cohort.commit_with_bound_speaker(self, root)
    }

    /// Advance one turn after every original member acknowledged Commit.
    pub(super) fn advance_fragment_cohort_cords(
        &self,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<bool, String> {
        self.require_committed_fragment_cohort(cohort)?;
        for member in &mut cohort.prepared {
            member
                .carrier
                .send_advance_fragment_cords(&member.receipt)?;
        }
        let mut ready = cohort
            .local
            .as_mut()
            .map(LocalParticipant::advance_cords)
            .transpose()?
            .unwrap_or(true);
        for member in &mut cohort.prepared {
            ready &= member
                .carrier
                .receive_advance_fragment_cords(&member.receipt)?;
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
        let mut stage_started = std::time::Instant::now();
        let mut mark = |stage: &str| {
            let now = std::time::Instant::now();
            let elapsed = now.saturating_duration_since(stage_started);
            stage_started = now;
            if elapsed >= std::time::Duration::from_millis(15) {
                let unix_nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |value| value.as_nanos());
                eprintln!(
                    "rehearsal drive {unix_nanos} {stage} {} us",
                    elapsed.as_micros()
                );
            }
        };
        cohort.terminal_round = None;
        self.require_committed_fragment_cohort(cohort)?;
        let mut result = FragmentRunProgress {
            progressed: false,
            kernels_drained: true,
            cords_terminal: true,
            pressured: false,
        };
        mark("validate");
        for member in &mut cohort.prepared {
            member.carrier.send_fragment_drive(&member.receipt)?;
        }
        mark("send");
        if let Some(local) = cohort.local.as_mut() {
            merge_progress(
                &mut result,
                local.drive(&mut self.host, control, cohort.chat_face.as_ref())?,
            );
        }
        mark("owner worker");
        let mut refusal = None;
        for (ordinal, member) in cohort.prepared.iter_mut().enumerate() {
            let reply = member.carrier.receive_fragment_drive(&member.receipt)?;
            mark(if ordinal == 0 {
                "member 0 reply"
            } else {
                "member 1 reply"
            });
            let progress = match reply {
                super::carrier::DriveReply::Progress(progress) => progress,
                super::carrier::DriveReply::Refused(code) => {
                    refusal.get_or_insert(code);
                    continue;
                }
            };
            merge_progress(&mut result, progress);
        }
        // Cancellation after a refusal requires the responses from the whole
        // round. A missing response leaves the original cohort uncertain.
        if let Some(code) = refusal {
            cohort.drive_refused = true;
            return Err(format!("member refused to drive fragments: {code}"));
        }
        if let Some(local) = cohort.local.as_mut() {
            result.progressed |= local.deliver_clock_face(self)?;
        }
        if let (Some(local), Some(chat)) = (&mut cohort.local, &cohort.chat_face) {
            result.progressed |= local.deliver_chat_face(self, chat)?;
        }
        mark("face sources");
        if let (Some(local), Some(mask)) = (&mut cohort.local, &mut cohort.mask) {
            let face = if mask.needs_face(self.projected_face_revision()?)
                && (self.current_chat_fragment().is_some()
                    || (cohort.chat_face.is_none() && self.current_home_fragment().is_some()))
            {
                Some(self.local_face_snapshot()?)
            } else {
                None
            };
            result.progressed |= local.advance_mask(mask, face, cohort.spoken_turn.as_ref())?;
            result.pressured |= mask.is_pending();
        }
        mark("mask");
        if let (Some(local), Some(turn)) = (&mut cohort.local, &mut cohort.spoken_turn) {
            result.progressed |= local.advance_spoken_turn(self, turn, cohort.mask.as_ref())?;
            result.pressured |= turn.has_pending_turn();
        }
        mark("spoken turn");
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
            || cohort
                .local
                .as_ref()
                .is_some_and(|part| !part.is_committed_for(&self.host, &cohort.play))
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
        let mut first_error = None;
        if let Some(local) = cohort.local.as_mut() {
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

    /// Commit only after every authenticated assignment is accounted for and
    /// Started is durably retained. The caller keeps custody of every carrier
    /// and receipt across an uncertain send or response.
    fn commit_prepared_fragment_members(
        &mut self,
        root: &Path,
        members: &mut [PreparedFragmentMember],
        local: &mut Option<LocalParticipant>,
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
        let local_advertisement = self.host.advertisement().clone();
        let preparations: Vec<_> = members
            .iter()
            .map(|member| (&member.selection.member.host_advertisement, &member.receipt))
            .chain(
                local
                    .iter()
                    .map(|part| (&local_advertisement, part.receipt())),
            )
            .collect();
        let (play, wake) = self.host.acknowledge_member_fragment_preparations(
            &proposal.wake,
            &proposal.plan,
            &preparations,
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
        if let Some(part) = local.as_ref() {
            part.confirm_cords()?;
        }
        for member in members.iter_mut() {
            member.carrier.confirm_fragment_cords(&member.receipt)?;
        }
        super::super::continuing::startup::retain_acknowledgment(self, root, play, wake)?;
        if let Some(part) = local.as_mut() {
            let scope = self
                .session
                .realization()
                .ok_or("retained Started scope is absent")?;
            let play = scope
                .play
                .as_ref()
                .ok_or("retained Started Play is absent")?;
            let startup = conduit_std_host::body_execution::CommittedBodyStartup::from_retained(
                self.session.evidence(),
                &scope.plan,
                play,
            )?;
            part.commit(&self.host, &scope.plan, &startup)?;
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

fn merge_progress(result: &mut FragmentRunProgress, progress: FragmentRunProgress) {
    result.progressed |= progress.progressed;
    result.kernels_drained &= progress.kernels_drained;
    result.cords_terminal &= progress.cords_terminal;
    result.pressured |= progress.pressured;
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
