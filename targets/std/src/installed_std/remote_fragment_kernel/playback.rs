//! Exact selected audio/play Host Calls on a funded member fragment.
use super::super::audio_play_back;
use super::InstalledRemoteFragment;
use crate::hosted_audio::{
    HostedPlaybackSelection, PlaybackLifecycle, PlaybackReport, PlaybackSession,
};
use conduit_core::PlanFragment;
use conduit_kernel::{
    scheduler::{HostCallCancellation, HostCallRequest},
    HostCallDisposition, HostCallOutcome, NodeId,
};

pub(super) type Sessions = Vec<(NodeId, PlaybackSession)>;

pub(crate) fn preparation_bytes(
    fragment: &PlanFragment,
    selection: Option<&HostedPlaybackSelection>,
) -> Result<usize, String> {
    let count = selected_playbacks(fragment).count();
    if count == 0 {
        return Ok(0);
    }
    let selection =
        selection.ok_or("remote audio/play requires an installed playback selection")?;
    let backing = crate::hosted_audio::startup_chime::layout::preparation_bytes(selection)?;
    selected_playbacks(fragment).try_fold(0_usize, |total, placement| {
        let staged = if placement.implementation_id.as_str()
            == conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
        {
            crate::hosted_audio::observed_reply_backing_bytes(selection)
        } else {
            selection.staged_backing_bytes()
        }
        .ok_or("remote audio/play staging backing overflow")?;
        total
            .checked_add(backing)
            .and_then(|bytes| bytes.checked_add(staged))
            .and_then(|bytes| bytes.checked_add(core::mem::size_of::<(NodeId, PlaybackSession)>()))
            .ok_or_else(|| "remote audio/play preparation backing overflow".into())
    })
}

fn selected_playbacks(fragment: &PlanFragment) -> impl Iterator<Item = &conduit_core::PlannedGear> {
    fragment
        .placements
        .iter()
        .filter(|placement| audio_play_back::supports(placement))
}

impl InstalledRemoteFragment {
    pub(crate) fn prepare_playback_sessions(
        &mut self,
        fragment: &PlanFragment,
        selected: Option<&HostedPlaybackSelection>,
    ) -> Result<(), String> {
        self.playback = selected_playbacks(fragment)
            .map(|placement| {
                let node = self
                    .lowered
                    .identity
                    .node_for_placement(&placement.placement_id)
                    .ok_or("remote audio/play has no exact lowered node")?;
                Ok((node, audio_play_back::prepare_session(placement, selected)?))
            })
            .collect::<Result<_, String>>()?;
        Ok(())
    }

    pub fn playback_reports(&self) -> impl Iterator<Item = (NodeId, PlaybackReport)> + '_ {
        self.playback
            .iter()
            // Reply observations are emitted on the checked completion Fore.
            .filter(|(_, session)| !matches!(session, PlaybackSession::Observed(_)))
            .map(|(node, session)| (*node, session.report()))
    }

    pub(crate) fn complete_playback_host_call(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        if !self.playback_request(request.node, request.call)? {
            return Ok(false);
        }
        if !self.scheduler.host_call_is_pending(request) {
            return Err("remote audio/play no longer owns the dispatched request".into());
        }
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|operation| operation.node == request.node && operation.call == request.call)
            .ok_or("remote playback request has no exact lowered operation")?;
        let session = self
            .playback
            .iter_mut()
            .find(|(node, _)| *node == request.node)
            .map(|(_, session)| session)
            .ok_or("remote audio/play has no exact prepared session")?;
        let outcome = audio_play_back::execute_request(
            &mut self.scheduler,
            session,
            request.input.value,
            operation.contract_id.as_str(),
        )?;
        self.complete_host_call(request, outcome)?;
        Ok(true)
    }

    pub(crate) fn cancel_playback_host_call(
        &mut self,
        cancellation: HostCallCancellation,
    ) -> Result<bool, String> {
        if !self.playback_request(cancellation.node, cancellation.call)? {
            return Ok(false);
        }
        let session = self
            .playback
            .iter_mut()
            .find(|(node, _)| *node == cancellation.node)
            .map(|(_, session)| session)
            .ok_or("remote audio/play cancellation has no exact prepared session")?;
        stop(session)?;
        self.scheduler
            .complete_host_call(
                cancellation.node,
                cancellation.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Cancelled,
                    output: None,
                    failure: None,
                },
            )
            .map_err(|error| format!("complete remote audio/play cancellation: {error:?}"))?;
        Ok(true)
    }

    fn playback_request(
        &self,
        node: NodeId,
        call: conduit_kernel::HostCallId,
    ) -> Result<bool, String> {
        self.lowered
            .host_calls
            .iter()
            .find(|operation| operation.node == node && operation.call == call)
            .map(|operation| audio_play_back::supports_call(operation.contract_id.as_str()))
            .ok_or_else(|| "remote playback request has no exact lowered operation".into())
    }

    pub(crate) fn stop_playback_sessions(&mut self) -> Result<(), String> {
        let mut first_error = None;
        for (_, session) in &mut self.playback {
            if let Err(error) = stop(session) {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

fn stop(session: &mut PlaybackSession) -> Result<(), String> {
    if session.lifecycle() == PlaybackLifecycle::StoppedClosed {
        return Ok(());
    }
    session
        .stop()
        .map_err(|error| format!("stop exact remote audio/play: {error:?}"))
}
