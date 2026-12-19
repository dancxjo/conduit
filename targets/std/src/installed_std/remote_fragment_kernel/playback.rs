//! Poll the selected playback process from the original member fragment.
use super::*;
use crate::hosted_audio::{AlsaAplaySession, HostedPlaybackSelection};
use crate::installed_std::audio_play_back;
use conduit_kernel::scheduler::HostCallCancellation;
use std::task::Poll;

pub(super) struct RemotePlayback {
    node: conduit_kernel::NodeId,
    session: AlsaAplaySession,
    pending: Option<HostCallRequest>,
}

fn selected_output<'a>(
    fragment: &'a PlanFragment,
    speaker: Option<&'a HostedPlaybackSelection>,
) -> Result<Option<(&'a conduit_core::PlacementId, &'a HostedPlaybackSelection)>, String> {
    let mut placements = fragment.placements.iter().filter(|placement| {
        placement.implementation_id.as_str()
            == conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
    });
    let Some(placement) = placements.next() else {
        return Ok(None);
    };
    if !cfg!(target_os = "linux") || placements.next().is_some() {
        return Err("member playback requires exactly one Linux direct speaker".into());
    }
    let selected = audio_play_back::selected_playback(placement, speaker)?;
    if !selected.uses_direct_playback() {
        return Err("member playback needs the checked direct ALSA pipe".into());
    }
    Ok(Some((&placement.placement_id, selected)))
}

impl InstalledRemoteFragment {
    /// Observe the selected sink before its physical process is retired.
    pub fn member_playback_report(
        &self,
        placement: &conduit_core::PlacementId,
        drained_only: bool,
    ) -> Option<crate::hosted_audio::PlaybackReport> {
        let playback = self.playback.as_ref()?;
        if self.lowered.identity.placement_for_node(playback.node) != Some(placement)
            || (drained_only
                && playback.session.lifecycle() != crate::hosted_audio::PlaybackLifecycle::Drained)
        {
            return None;
        }
        Some(playback.session.report())
    }

    pub(crate) fn playback_backing_bytes(
        fragment: &PlanFragment,
        speaker: Option<&HostedPlaybackSelection>,
    ) -> Result<usize, String> {
        let has_playback = fragment.placements.iter().any(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
        });
        if !has_playback {
            return Ok(0);
        }
        let speaker = speaker.ok_or("member playback has no initialized speaker")?;
        // The retained selection contains only the cloned Boot and endpoint
        // strings. Codec and advertisement checks also require bounded scratch.
        speaker
            .backing_bytes()
            .checked_add(64 * 1024)
            .ok_or_else(|| "member playback backing extent overflow".into())
    }

    pub(crate) fn attach_member_playback(
        &mut self,
        fragment: &PlanFragment,
        speaker: Option<&HostedPlaybackSelection>,
    ) -> Result<(), String> {
        if let Some((placement, selected)) = selected_output(fragment, speaker)? {
            let mut nodes = self
                .lowered
                .nodes
                .iter()
                .filter(|node| &node.placement_id == placement);
            let node = nodes
                .next()
                .filter(|_| nodes.next().is_none())
                .ok_or("member speaker lacks one exact lowered placement")?
                .node;
            if !self.lowered.host_calls.iter().any(|call| {
                call.node == node && call.contract_id.as_str() == audio_play_back::HOST_CALL
            }) {
                return Err("member speaker lacks the planned playback Host Call".into());
            }
            self.playback = Some(RemotePlayback {
                node,
                session: AlsaAplaySession::resolved(selected.clone()),
                pending: None,
            });
        }
        Ok(())
    }

    pub(crate) fn begin_member_playback(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        if self.host_request_view(request)?.contract_id.as_str() != audio_play_back::HOST_CALL {
            return Ok(false);
        }
        let playback = self
            .playback
            .as_mut()
            .ok_or("member playback session is absent")?;
        if playback.pending.is_some() || playback.node != request.node {
            return Err(
                "member playback request differs from its original pending operation".into(),
            );
        }
        playback.pending = Some(request);
        Ok(true)
    }

    pub(crate) fn poll_member_playback(&mut self) -> Result<bool, String> {
        let Some(playback) = &mut self.playback else {
            return Ok(false);
        };
        let Some(request) = playback.pending else {
            return Ok(false);
        };
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read retained playback input: {error:?}"))?;
        let result = if input == audio_play_back::DRAIN_MARKER {
            playback.session.poll_drain()
        } else {
            #[cfg(target_os = "linux")]
            {
                playback.session.poll_write_frame(input)
            }
            #[cfg(not(target_os = "linux"))]
            {
                return Err("member playback requires Linux".into());
            }
        };
        let outcome = match result {
            Ok(Poll::Pending) => return Ok(false),
            Ok(Poll::Ready(())) => HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
            Err(error) => audio_play_back::failure_outcome(error),
        };
        playback.pending = None;
        self.complete_host_call(request, outcome)?;
        Ok(true)
    }

    pub(crate) fn cancel_member_playback(
        &mut self,
        cancellation: HostCallCancellation,
    ) -> Result<bool, String> {
        let Some(playback) = &mut self.playback else {
            return Ok(false);
        };
        let Some(request) = playback.pending else {
            return Ok(false);
        };
        if (request.node, request.request, request.call)
            != (cancellation.node, cancellation.request, cancellation.call)
        {
            return Ok(false);
        }
        playback
            .session
            .stop()
            .map_err(|error| format!("stop pending member playback: {error:?}"))?;
        playback.pending = None;
        self.complete_host_call(
            request,
            HostCallOutcome {
                disposition: HostCallDisposition::Cancelled,
                output: None,
                failure: None,
            },
        )?;
        Ok(true)
    }

    pub(crate) fn retire_member_playback(&mut self) -> Result<(), String> {
        if let Some(playback) = &mut self.playback {
            playback
                .session
                .stop()
                .map_err(|error| format!("retire member playback: {error:?}"))?;
            self.playback = None;
        }
        Ok(())
    }
}
