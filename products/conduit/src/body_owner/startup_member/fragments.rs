//! Original owner custody of Prepared receipts and the durable Started cut.
#![allow(dead_code)] // Wired when installed owner planning selects the multi-host path.

use super::{carrier::Carrier, Owner, StartupMemberSelection};
use crate::durable_host_control::startup_member::FragmentRunProgress;
use conduit_body::{BodyPlayIdentity, PreparedBodyFragment};
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_std_host::MemberFragmentPreparationReceipt;

#[path = "fragments/cohort_completion.rs"]
mod cohort_completion;
#[path = "fragments/cohort_drive.rs"]
mod cohort_drive;
#[path = "fragments/cohort_run.rs"]
mod cohort_run;
pub(super) use cohort_run::FragmentCohortRunTurn;
#[path = "fragments/resident_participant.rs"]
mod resident_participant;
#[path = "fragments/local_participant.rs"]
mod local_participant;
use resident_participant::ResidentParticipant;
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
    drive: cohort_drive::DriveRound,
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
            drive: cohort_drive::DriveRound::Ready,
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
    run: cohort_run::FragmentRun,
    prepared: Vec<PreparedFragmentMember>,
    resident: Option<ResidentParticipant>,
    unacknowledged: Option<(Box<Carrier>, String)>,
}

impl FragmentMemberCohort {
    pub(super) fn play(&self) -> &BodyPlayIdentity {
        &self.play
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
        if self.host.is_playing() || proposal.play.is_some() || members.is_empty() {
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
        let has_resident = if let Some(scope) = owner_scope {
            let resident_count = scope.single_fragment_residents().count();
            if resident_count != scope.local_fragments().count() {
                return Err(
                    "coordinating Host has a split fragment outside its resident kernel".into(),
                );
            }
            covered += resident_count;
            resident_count != 0
        } else {
            false
        };
        if covered != total || (!has_resident && members.len() < 2) {
            return Err("fragment cohort does not cover the exact Body assignment".into());
        }
        let mut carriers = Vec::with_capacity(members.len());
        // An independently selected Host can prepare its challenge while the
        // owner contacts the next Host. Prepare stays after every Resume ACK.
        for &selection in members {
            let mut carrier = Carrier::connect(self, selection)?;
            carrier.begin_authentication(
                self,
                selection,
                &proposal.wake,
                &proposal.plan,
                &play,
                maximum_millis,
            )?;
            carriers.push((selection, carrier));
        }
        for (selection, carrier) in &mut carriers {
            carrier.finish_authentication(self, selection, maximum_millis)?;
        }
        let resident = has_resident
            .then(|| {
                ResidentParticipant::prepare(
                    &mut self.host,
                    &proposal.wake,
                    &proposal.plan,
                    &play,
                    sources,
                )
            })
            .transpose()?;
        let mut cohort = FragmentMemberCohort {
            play: play.clone(),
            abort_started: false,
            terminal_round: None,
            run,
            prepared: Vec::with_capacity(members.len()),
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

    /// Prepare one planned inter-member Cord. Arm the selected sink before
    /// submitting both handshakes, then wait for the two exact acknowledgments.
    pub(super) fn prepare_next_fragment_cohort_cord(
        &self,
        cohort: &mut FragmentMemberCohort,
        index: usize,
    ) -> Result<bool, String> {
        use crate::durable_host_control::startup_member::FragmentCordRequest;
        if cohort.abort_started || cohort.unacknowledged.is_some() {
            return Err("fragment Cord requires definitively prepared member custody".into());
        }
        let proposal = self
            .session
            .realization()
            .filter(|proposal| proposal.play.is_none())
            .ok_or("fragment Cord requires the original unstarted proposal")?;
        let selected = proposal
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
            .flat_map(|plan| &plan.fragments)
            .flat_map(|fragment| {
                fragment.connections.iter().filter_map(|cord| {
                    let line = cord.selected_line.as_ref()?;
                    (line.binding.source.host_id == fragment.host_id
                        && line.binding.source.boot_id == fragment.boot_id)
                        .then_some((&fragment.plan_id, &cord.connection_id))
                })
            })
            .nth(index);
        let Some((plot_plan, connection)) = selected else {
            return Ok(false);
        };
        let local = |direction| {
            let mut exact = None;
            for (member_index, member) in cohort.prepared.iter().enumerate() {
                self.require_current_native_member(&member.selection.member)?;
                let scope = PreparedBodyFragment::prepare_for_host(
                    &proposal.wake,
                    &proposal.plan,
                    &cohort.play,
                    &member.selection.member.host_advertisement,
                )
                .map_err(|_| "fragment Cord host no longer matches the proposal")?;
                for slot in scope.local_fragments().flatten() {
                    let fragment = slot.fragment();
                    if &fragment.plan_id != plot_plan {
                        continue;
                    }
                    let selected = fragment.connections.iter().any(|cord| {
                        &cord.connection_id == connection
                            && cord.selected_line.as_ref().is_some_and(|line| {
                                let endpoint = match direction {
                                    RemoteCordDirection::Egress => &line.binding.source,
                                    RemoteCordDirection::Ingress => &line.binding.sink,
                                };
                                endpoint.host_id == fragment.host_id
                                    && endpoint.boot_id == fragment.boot_id
                            })
                    });
                    if !selected {
                        continue;
                    }
                    let receipt = member
                        .receipt
                        .fragments
                        .iter()
                        .find(|receipt| {
                            receipt.fragment_id == fragment.fragment_id
                                && receipt.play.plan_id == fragment.plan_id
                        })
                        .ok_or("member receipt omitted the exact Cord endpoint")?;
                    if exact.replace((member_index, receipt.clone())).is_some() {
                        return Err("member Cord endpoint appears more than once".into());
                    }
                }
            }
            exact.ok_or_else(|| "member Cord endpoint is absent".to_string())
        };
        let (source_index, source) = local(RemoteCordDirection::Egress)?;
        let (sink_index, sink) = local(RemoteCordDirection::Ingress)?;
        if source_index == sink_index {
            return Err("protected Cord requires two independently prepared members".into());
        }
        let cord = FragmentCordRequest {
            connection: connection.clone(),
            source,
            sink,
        };
        cohort.prepared[sink_index]
            .carrier
            .arm_fragment_cord(&cord)?;
        cohort.prepared[sink_index]
            .carrier
            .send_prepare_fragment_cord(&cord)?;
        cohort.prepared[source_index]
            .carrier
            .send_prepare_fragment_cord(&cord)?;
        cohort.prepared[sink_index]
            .carrier
            .receive_prepared_fragment_cord(&cord)?;
        cohort.prepared[source_index]
            .carrier
            .receive_prepared_fragment_cord(&cord)?;
        Ok(true)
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
        self.commit_prepared_fragment_members(root, &mut cohort.prepared, &mut cohort.resident)
    }

    /// Advance one turn after every original member acknowledged Commit.
    pub(super) fn advance_fragment_cohort_cords(
        &self,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<bool, String> {
        self.require_committed_fragment_cohort(cohort)?;
        let mut ready = true;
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
    ) -> Result<FragmentRunProgress, String> {
        cohort.terminal_round = None;
        self.require_committed_fragment_cohort(cohort)?;
        use cohort_drive::{empty_progress, fold_round, merge, DriveRound};
        let mut result = empty_progress();
        if cohort.resident.is_none() {
            for member in &mut cohort.prepared {
                merge(
                    &mut result,
                    member.carrier.drive_fragments(&member.receipt)?,
                );
            }
        } else {
            for member in &mut cohort.prepared {
                member
                    .drive
                    .send(|| member.carrier.send_fragment_drive(&member.receipt))?;
            }
            for member in &mut cohort.prepared {
                if let DriveRound::Waiting(sent_at) = member.drive {
                    member
                        .drive
                        .poll(|| member.carrier.poll_fragment_drive(&member.receipt, sent_at))?;
                }
            }
            result = fold_round(result, cohort.prepared.iter().map(|member| member.drive)).0;
            for member in &mut cohort.prepared {
                member.drive.recycle_nonterminal_answer();
            }
        }
        if let Some(resident) = &mut cohort.resident {
            let members_finished =
                result.kernels_drained && result.cords_terminal && !result.pressured;
            let resident_finished = if members_finished {
                resident.drive_stop(&self.host)?
            } else {
                resident.drive(&self.host)?
            };
            resident.publish_faces(self)?;
            result.kernels_drained &= resident_finished;
        }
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
        let mut first_error = cohort
            .resident
            .as_mut()
            .and_then(|resident| resident.abort(&mut self.host).err());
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
        resident: &mut Option<ResidentParticipant>,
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
        let preparations: Vec<_> = members
            .iter()
            .map(|member| (&member.selection.member.host_advertisement, &member.receipt))
            .collect();
        let (play, wake) = self.host.acknowledge_fragment_and_resident_preparations(
            &proposal.wake,
            &proposal.plan,
            &preparations,
            resident.as_ref().map(|participant| &participant.prepared),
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
        super::super::continuing::startup::retain_acknowledgment(self, root, play.clone(), wake)?;
        if let Some(resident) = resident {
            let scope = self
                .session
                .realization()
                .ok_or("resident Started scope is absent")?;
            let startup = conduit_std_host::body_execution::CommittedBodyStartup::from_retained(
                self.session.evidence(),
                &scope.plan,
                &play,
            )?;
            resident.commit(&startup)?;
            resident.publish_patchbay(self);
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
