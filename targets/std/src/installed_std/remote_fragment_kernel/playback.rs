//! Selected audio playback custody on one original remote-compatible fragment.
use super::super::audio_play_back;
use super::*;
use crate::hosted_audio::{HostedPlaybackSelection, PlaybackLifecycle, PlaybackSession};
use conduit_kernel::{scheduler::HostCallCancellation, NodeId};

pub(super) type Sessions = Vec<(NodeId, PlaybackSession)>;

impl InstalledRemoteFragment {
    pub fn playback_reports(
        &self,
    ) -> impl Iterator<Item = (NodeId, crate::hosted_audio::PlaybackReport)> + '_ {
        self.playback
            .iter()
            .map(|(node, session)| (*node, session.report()))
    }

    /// Complete audio work only on a fragment backed by in-process proof sinks.
    #[cfg(feature = "playback-fixture")]
    pub fn complete_fixture_audio_host_call(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        if self.playback.is_empty()
            || self
                .playback
                .iter()
                .any(|(_, session)| !matches!(session, PlaybackSession::Fake(_)))
        {
            return Err("fixture audio requires an in-process playback session".into());
        }
        if self.complete_pcm_conversion_host_call(request)? {
            return Ok(true);
        }
        self.complete_playback_host_call(request)
    }

    pub(crate) fn standing_playback_preparation_bytes(
        selected: &HostedPlaybackSelection,
    ) -> Result<usize, String> {
        selected
            .standing_preparation_bytes()?
            .checked_add(core::mem::size_of::<(NodeId, PlaybackSession)>())
            .ok_or_else(|| "standing playback backing overflow".into())
    }

    pub(crate) fn prepare_playback_sessions(
        &mut self,
        fragment: &PlanFragment,
        selected: Option<&HostedPlaybackSelection>,
    ) -> Result<(), String> {
        self.playback = fragment
            .placements
            .iter()
            .filter(|placement| audio_play_back::supports(placement))
            .map(|placement| {
                let node = self
                    .lowered
                    .identity
                    .node_for_placement(&placement.placement_id)
                    .ok_or("selected remote audio/play has no exact lowered node")?;
                Ok((node, audio_play_back::prepare_session(placement, selected)?))
            })
            .collect::<Result<_, String>>()?;
        Ok(())
    }

    pub(crate) fn complete_playback_host_call(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|op| op.node == request.node && op.call == request.call)
            .ok_or("remote playback request has no exact lowered operation")?;
        if !audio_play_back::supports_call(operation.contract_id.as_str()) {
            return Ok(false);
        }
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote audio/play input: {error:?}"))?;
        let session = self
            .playback
            .iter_mut()
            .find(|(node, _)| *node == request.node)
            .map(|(_, session)| session)
            .ok_or("remote audio/play has no exact prepared session")?;
        let (mut outcome, completion) =
            audio_play_back::execute(session, operation.contract_id.as_str(), input);
        if let Some(bytes) = completion {
            let value = self
                .scheduler
                .store_host_value(&bytes)
                .map_err(|error| format!("store remote reply playback completion: {error:?}"))?;
            outcome.output = Some(
                conduit_kernel::BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                    .map_err(|error| {
                        format!("bound remote reply playback completion: {error:?}")
                    })?,
            );
        }
        self.complete_host_call(request, outcome)?;
        Ok(true)
    }

    pub(crate) fn cancel_playback_host_call(
        &mut self,
        cancellation: HostCallCancellation,
    ) -> Result<bool, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|op| op.node == cancellation.node && op.call == cancellation.call)
            .ok_or("remote playback cancellation has no exact lowered operation")?;
        if !audio_play_back::supports_call(operation.contract_id.as_str()) {
            return Ok(false);
        }
        let session = self
            .playback
            .iter_mut()
            .find(|(node, _)| *node == cancellation.node)
            .map(|(_, session)| session)
            .ok_or("remote playback cancellation has no exact prepared session")?;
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
