//! Affine fragment and selected socket custody on the coordinating Host.
use super::cohort_completion::ReleaseOutcome;
#[cfg(unix)]
use crate::durable_host_control::startup_member::{
    drive_member_turn, SelectedTcpCords, TcpPreparation,
};
use crate::durable_host_control::startup_member::{FragmentCordRequest, FragmentRunProgress};
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};
use conduit_std_host::{
    body_execution::CommittedBodyStartup, CommittedMemberFragments,
    MemberFragmentPreparationReceipt, PreparedMemberFragments, RunControl, StdHost,
};
use std::path::Path;

pub(super) struct LocalParticipant {
    prepared: PreparedMemberFragments,
    active: Option<CommittedMemberFragments>,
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
            #[cfg(unix)]
            sockets: SelectedTcpCords::default(),
            expires_at_millis,
            release: ReleaseOutcome::Pending,
        }
    }

    pub(super) fn receipt(&self) -> &MemberFragmentPreparationReceipt {
        self.prepared.receipt()
    }

    pub(super) fn is_committed_for(&self, host: &StdHost, play: &BodyPlayIdentity) -> bool {
        let receipt = self.receipt();
        let current = host.advertisement();
        self.active.is_some()
            && self.release == ReleaseOutcome::Pending
            && &receipt.global_play == play
            && receipt.host_id == current.host_id
            && receipt.boot_id == current.boot_id
            && receipt.offer_generation == current.offer_generation
    }

    pub(super) fn confirm_cords(&self) -> Result<(), String> {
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
        chat: Option<&super::chat_face::CohortChatFace>,
        patchbay: Option<&mut super::PreparedPatchbay>,
    ) -> Result<FragmentRunProgress, String> {
        #[cfg(unix)]
        {
            let active = self
                .active
                .as_mut()
                .ok_or("owner fragments are not committed")?;
            drive_member_turn(
                active,
                host,
                self.prepared.receipt(),
                control,
                self.expires_at_millis,
                chat.and_then(|chat| chat.input_for(self.prepared.receipt())),
                patchbay.and_then(|patchbay| patchbay.input_for(self.prepared.receipt())),
            )
        }
        #[cfg(not(unix))]
        {
            let _ = (host, control, chat, patchbay);
            Err("owner fragment execution requires a native Unix Host".into())
        }
    }

    pub(super) fn deliver_resident_faces(&mut self, owner: &mut super::Owner) -> Result<bool, String> {
        let active = self
            .active
            .as_mut()
            .ok_or("cohort clock fragments are not committed")?;
        let mut progressed = false;
        for fragment in active.iter_mut() {
            if let Some(frame) = fragment.runtime_mut().take_member_clock_face() {
                progressed |= owner.retain_cohort_resident_face(frame)?;
            }
        }
        Ok(progressed)
    }

    pub(super) fn deliver_chat_face(
        &mut self,
        owner: &mut super::Owner,
        chat: &super::chat_face::CohortChatFace,
    ) -> Result<bool, String> {
        let active = self
            .active
            .as_mut()
            .ok_or("cohort Chat fragments are not committed")?;
        chat.deliver(owner, self.prepared.receipt(), active)
    }

    pub(super) fn observe_mask_playback(
        &self,
        mask: &mut super::mask_boundary::MaskBoundary,
    ) -> Result<(), String> {
        if let Some(active) = self.active.as_ref() {
            mask.observe_playback(active, false)?;
        }
        Ok(())
    }

    pub(super) fn advance_mask(
        &mut self,
        mask: &mut super::mask_boundary::MaskBoundary,
        face: Option<conduit_face::Face>,
        turn: Option<&super::committed_turn::CommittedTurn>,
    ) -> Result<bool, String> {
        let active = self
            .active
            .as_mut()
            .ok_or("selected Mask fragments are not committed")?;
        let receipt = self.prepared.receipt();
        let speaker_is_available =
            turn.is_some_and(|turn| turn.speaker_is_available(receipt, active));
        mask.advance(receipt, active, face, speaker_is_available)
    }

    pub(super) fn advance_spoken_turn(
        &mut self,
        owner: &mut super::Owner,
        turn: &mut super::committed_turn::CommittedTurn,
        mask: Option<&super::mask_boundary::MaskBoundary>,
    ) -> Result<bool, String> {
        let active = self
            .active
            .as_mut()
            .ok_or("spoken input fragments are not committed")?;
        turn.advance(owner, self.prepared.receipt(), active, mask)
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
        if self.release == ReleaseOutcome::Unknown {
            return Err("original owner fragment release outcome is unknown".into());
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
