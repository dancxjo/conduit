//! Affine fragment and selected socket custody on the coordinating Host.
use super::{
    chat_ingress::ResidentChatIngress, cohort_completion::ReleaseOutcome,
    committed_turn::CommittedTurn, mask_boundary::MaskBoundary,
};
#[cfg(unix)]
use crate::durable_host_control::startup_member::{
    drive_owner_fragment_turn, SelectedTcpCords, TcpPreparation,
};
use crate::durable_host_control::startup_member::{
    playback_completions, FragmentCordRequest, FragmentPlaybackCompletion, FragmentRunProgress,
};
use conduit_body::{BodyPlan, PreparedBodyFragment, Wake};
use conduit_std_host::{
    body_execution::CommittedBodyStartup, CommittedMemberFragments,
    MemberFragmentPreparationReceipt, PreparedMemberFragments, RunControl, StdHost,
};
use std::path::Path;

pub(super) struct LocalParticipant {
    prepared: PreparedMemberFragments,
    active: Option<CommittedMemberFragments>,
    turn: Option<CommittedTurn>,
    mask: Option<MaskBoundary>,
    #[cfg(unix)]
    sockets: SelectedTcpCords,
    expires_at_millis: u64,
    pub(super) release: ReleaseOutcome,
}

impl LocalParticipant {
    pub(super) fn from_prepared(prepared: PreparedMemberFragments, expires_at_millis: u64) -> Self {
        Self {
            prepared,
            active: None,
            turn: None,
            mask: None,
            #[cfg(unix)]
            sockets: SelectedTcpCords::default(),
            expires_at_millis,
            release: ReleaseOutcome::Pending,
        }
    }

    pub(super) fn prepare_turn(
        &mut self,
        wake: &Wake,
        plan: &BodyPlan,
        host: &StdHost,
        body_name: &str,
        admitted_masks: Vec<conduit_face::PlannedMaskPlot>,
    ) -> Result<(), String> {
        self.mask = MaskBoundary::prepare(plan, self.receipt(), admitted_masks)?;
        self.turn =
            CommittedTurn::prepare(wake, plan, host.advertisement(), self.receipt(), body_name)?;
        Ok(())
    }

    pub(super) fn route_turn(&mut self, owner: &mut super::Owner) -> Result<(), String> {
        let Some(turn) = self.turn.as_mut().filter(|turn| turn.needs_route()) else {
            return Ok(());
        };
        let face = owner.local_face_snapshot()?;
        let (face, show) = if let Some(mask) = &mut self.mask {
            let active = self
                .active
                .as_mut()
                .ok_or("selected Mask fragment is not committed")?;
            let turn_play = &self.prepared.receipt().global_play;
            let property = if mask.speaks_direct_properties() {
                let property = turn.select_direct_property(turn_play)?.cloned();
                if !turn.is_pending() {
                    return Ok(());
                }
                property
            } else {
                None
            };
            mask.advance(active, &face, property.as_ref())?;
            if property.is_some() {
                return Ok(());
            }
            let Some((bound_face, show)) = mask.acknowledged_occurrence() else {
                return Ok(());
            };
            (bound_face.clone(), show.clone())
        } else {
            let Ok(show) = owner.selected_owner_show() else {
                return Ok(());
            };
            (face, show)
        };
        let proposal = owner
            .session
            .realization()
            .ok_or("committed turn has no current Body scope")?;
        let play = proposal
            .play
            .as_ref()
            .ok_or("committed turn has no current Body Play")?;
        let receipt = self.prepared.receipt();
        let selected = receipt
            .fragments
            .get(turn.fragment_index())
            .ok_or("committed turn has no retained fragment receipt")?;
        let scope = PreparedBodyFragment::prepare_for_host(
            &proposal.wake,
            &proposal.plan,
            play,
            owner.host.advertisement(),
        )
        .map_err(|_| "committed turn no longer belongs to the coordinator")?;
        let origin = scope
            .local_fragments()
            .flatten()
            .find(|origin| {
                origin.fragment().fragment_id == selected.fragment_id
                    && origin.fragment().plan_id == selected.play.plan_id
            })
            .ok_or("committed turn origin differs from the current Plan")?;
        turn.route(origin, play, &face, &show)
    }

    pub(super) fn deliver_spoken_chat(
        &mut self,
        resident: Option<&mut ResidentChatIngress>,
    ) -> Result<(), String> {
        if let Some(turn) = &mut self.turn {
            let active = self
                .active
                .as_mut()
                .ok_or("spoken turn fragment is not committed")?;
            turn.deliver_chat(active, resident)?;
        }
        Ok(())
    }

    pub(super) fn confirm_mask_playback(
        &mut self,
        remote_playback: impl Iterator<Item = FragmentPlaybackCompletion>,
    ) -> Result<(), String> {
        let Some(mask) = self.mask.as_mut().filter(|mask| mask.awaits_speaker()) else {
            return Ok(());
        };
        let active = self
            .active
            .as_ref()
            .ok_or("selected Mask fragment is not committed")?;
        let local_playback = playback_completions(active)?;
        let selected = &self.prepared.receipt().fragments;
        let local_playback = local_playback.into_iter().filter(|completion| {
            selected.iter().any(|fragment| fragment.play == completion.play)
        });
        if mask.confirm_speaker(local_playback.chain(remote_playback))? {
            if let Some(turn) = &mut self.turn {
                turn.complete_direct_property(&self.prepared.receipt().global_play)?;
            }
        }
        Ok(())
    }

    pub(super) fn mask_receipt(&self) -> Option<serde_json::Value> {
        self.mask.as_ref().and_then(MaskBoundary::receipt)
    }

    pub(super) fn committed_speech_receipt(&self) -> Option<serde_json::Value> {
        self.turn.as_ref()?.receipt(self.receipt())
    }

    pub(super) fn receipt(&self) -> &MemberFragmentPreparationReceipt {
        self.prepared.receipt()
    }

    pub(super) fn confirm_cords<'a>(
        &'a mut self,
        members: impl Iterator<Item = &'a MemberFragmentPreparationReceipt> + Clone,
    ) -> Result<(), String> {
        if let Some(mask) = &mut self.mask {
            mask.bind_effect_plays(self.prepared.receipt(), members)?;
        }
        self.prepared.require_planned_cord_coverage()
    }

    pub(super) fn prepare_cord(
        &mut self,
        host: &StdHost,
        root: &Path,
        wake: &Wake,
        plan: &BodyPlan,
        request: &FragmentCordRequest,
        arm_only: bool,
    ) -> Result<(), String> {
        #[cfg(unix)]
        {
            let play = self.receipt().global_play.clone();
            let scope = TcpPreparation {
                root,
                wake,
                plan,
                play: &play,
                expires_at_millis: self.expires_at_millis,
            };
            self.sockets
                .prepare(host, &mut self.prepared, scope, request, arm_only)
        }
        #[cfg(not(unix))]
        {
            let _ = (host, root, wake, plan, request, arm_only);
            Err("selected owner Cords require a native Unix Host".into())
        }
    }

    pub(super) fn commit(
        &mut self,
        host: &StdHost,
        plan: &BodyPlan,
        startup: &CommittedBodyStartup,
    ) -> Result<(), String> {
        if self.active.is_some() {
            return Err("owner fragment Commit already acknowledged".into());
        }
        self.active =
            Some(host.commit_member_fragment_preparation(&mut self.prepared, plan, startup)?);
        Ok(())
    }

    pub(super) fn advance_cords(&mut self) -> Result<bool, String> {
        #[cfg(unix)]
        {
            let remaining = self
                .expires_at_millis
                .saturating_sub(crate::durable_host::current_time_millis()?);
            let timeout = u32::try_from(remaining).map_err(|_| "owner Cord deadline invalid")?;
            if timeout == 0 {
                return Err("owner Cord startup deadline expired".into());
            }
            self.active
                .as_mut()
                .ok_or("owner fragments are not committed")?
                .advance_retained_tcp_startup(timeout)
        }
        #[cfg(not(unix))]
        Err("selected owner Cords require a native Unix Host".into())
    }

    pub(super) fn drive(
        &mut self,
        host: &mut StdHost,
        control: &RunControl,
    ) -> Result<FragmentRunProgress, String> {
        #[cfg(unix)]
        {
            let active = self
                .active
                .as_mut()
                .ok_or("owner fragments are not committed")?;
            let mut progress = drive_owner_fragment_turn(
                active,
                host,
                self.prepared.receipt(),
                control,
                self.expires_at_millis,
            )?;
            if let Some(turn) = &mut self.turn {
                progress.progressed |= turn.poll(active)?;
                progress.pressured |= turn.is_pending();
            }
            Ok(progress)
        }
        #[cfg(not(unix))]
        {
            let _ = (host, control);
            Err("owner fragment execution requires a native Unix Host".into())
        }
    }

    pub(super) fn release_prepared(&mut self, host: &mut StdHost) -> Result<(), String> {
        if self.active.is_some() {
            return Err("owner fragment Abort requires uncommitted custody".into());
        }
        self.stop(host)
    }

    pub(super) fn stop(&mut self, host: &mut StdHost) -> Result<(), String> {
        if self.release == ReleaseOutcome::Released {
            return Ok(());
        }
        let result = match self.active.as_mut() {
            Some(active) => active
                .iter_mut()
                .try_for_each(|fragment| fragment.runtime_mut().cancel())
                .and_then(|()| host.release_committed_member_fragments(active)),
            None => host.release_member_fragment_preparation(&mut self.prepared),
        };
        self.release = if result.is_ok() {
            #[cfg(unix)]
            {
                self.sockets = SelectedTcpCords::default();
            }
            ReleaseOutcome::Released
        } else {
            ReleaseOutcome::Unknown
        };
        result
    }

    pub(super) fn release_completed(&mut self, host: &mut StdHost) {
        let released = self
            .active
            .as_mut()
            .is_some_and(|active| host.release_completed_member_fragments(active).is_ok());
        self.release = if released {
            ReleaseOutcome::Released
        } else {
            ReleaseOutcome::Unknown
        };
    }
}
