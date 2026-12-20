//! One bounded turn of the original committed member kernel.
use super::*;
use crate::{RemoteBodyTimeStepRefusal, RunControl};
use conduit_kernel::scheduler::SchedulerStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberKernelTurn {
    HostWork,
    Scheduler(SchedulerStatus),
}

impl CommittedMemberFragments {
    /// Advance one selected local fragment. One due completion, one Host Call
    /// dispatch, or one kernel step can progress in a turn.
    pub fn advance_member_kernel(
        &mut self,
        host: &mut StdHost,
        play: &ActivePlayIdentity,
        timer: &mut impl TimerAdapter,
        control: &RunControl,
    ) -> Result<MemberKernelTurn, String> {
        self.advance_member_kernel_with_chat(host, play, timer, control, None)
    }

    /// Advance one selected fragment with its explicitly retained Chat receipt owner.
    pub fn advance_member_kernel_with_chat(
        &mut self,
        host: &mut StdHost,
        play: &ActivePlayIdentity,
        timer: &mut impl TimerAdapter,
        control: &RunControl,
        chat: Option<&mut dyn crate::body_execution::ChatInteractionHost>,
    ) -> Result<MemberKernelTurn, String> {
        self.advance_member_kernel_with_owner_receivers(host, play, timer, control, chat, None)
    }

    /// Advance a selected owner-local fragment with its retained interaction receivers.
    /// Remote member drives supply no owner receivers.
    pub fn advance_member_kernel_with_owner_receivers(
        &mut self,
        host: &mut StdHost,
        play: &ActivePlayIdentity,
        timer: &mut impl TimerAdapter,
        control: &RunControl,
        chat: Option<&mut dyn crate::body_execution::ChatInteractionHost>,
        patchbay: Option<&mut dyn crate::body_execution::PatchbayInteractionHost>,
    ) -> Result<MemberKernelTurn, String> {
        if let Some(memory) = &self.memory {
            host.kernel_resources.require_input_memory_owner(memory)?;
        }
        let part = self
            .fragments
            .iter_mut()
            .find(|part| part.identity() == play)
            .ok_or("member kernel turn requires the exact committed Play")?;
        if !part.matches_current_host(host.advertisement()) {
            return Err("member kernel turn belongs to another Host incarnation".into());
        }
        if control.stop_requested() {
            if part.runtime_mut().native_clock_retiring()? {
                return Ok(MemberKernelTurn::HostWork);
            }
            part.retire_finite_microphone()?;
            part.runtime_mut().retire_member_playback()?;
            part.runtime_mut().retire_speech_streams();
            part.runtime_mut().retire_speech_commit();
            part.runtime_mut().retire_spoken_artifacts();
            part.runtime_mut()
                .cancel_member_model_stream(host.local_model.as_deref_mut());
            part.runtime_mut().cancel()?;
            return Ok(MemberKernelTurn::Scheduler(SchedulerStatus::Cancelled));
        }
        let qualified = match part.check_body_time(timer) {
            Ok(()) => true,
            Err(RemoteBodyTimeStepRefusal::NotQualified) => false,
            Err(refusal) => return Err(format!("member kernel clock: {refusal:?}")),
        };
        if let Some(cancellation) = part.runtime_mut().next_member_host_cancellation() {
            if !part.runtime_mut().cancel_native_clock(cancellation)
                && !part.runtime_mut().cancel_member_deadline(cancellation)?
                && !part.cancel_finite_microphone_pull(cancellation)?
                && !part.runtime_mut().cancel_member_playback(cancellation)?
                && !part.runtime_mut().cancel_speech_pull(cancellation)?
                && !part
                    .runtime_mut()
                    .cancel_pending_whisper_clip(cancellation)?
                && !part.runtime_mut().cancel_pending_member_model_stream(
                    cancellation,
                    host.local_model.as_deref_mut(),
                )?
            {
                return Err(
                    "member kernel has no installed cancellation provider for this call".into(),
                );
            }
            return Ok(MemberKernelTurn::HostWork);
        }
        if part.runtime_mut().poll_member_deadline(timer)?
            || part.runtime_mut().poll_native_clock()?
            || part.runtime_mut().poll_member_clock_face()?
            || part.runtime_mut().poll_member_playback()?
            || part
                .runtime_mut()
                .poll_speech_pull(host.speech_synthesis.as_ref(), || control.stop_requested())?
            || host.poll_remote_body_conversation_context(part)?
            || host.poll_remote_finite_microphone(part, || control.stop_requested())?
            || part
                .runtime_mut()
                .poll_member_whisper_clip(host.speech_recognition.as_mut(), || {
                    control.stop_requested()
                })?
            || part
                .runtime_mut()
                .poll_member_model_stream(host.local_model.as_deref_mut(), || {
                    control.stop_requested()
                })?
        {
            return Ok(MemberKernelTurn::HostWork);
        }
        if let Some(request) = part.runtime_mut().next_host_request() {
            if let Some(chat) = chat {
                if part
                    .runtime_mut()
                    .complete_admitted_chat_submission(request, chat)?
                {
                    return Ok(MemberKernelTurn::HostWork);
                }
            }

            if let Some(patchbay) = patchbay {
                if part
                    .runtime_mut()
                    .complete_admitted_patchbay_interaction(request, patchbay)?
                {
                    return Ok(MemberKernelTurn::HostWork);
                }
            }

            if part.runtime_mut().arm_member_deadline(request, timer)?
                || part.runtime_mut().dispatch_native_clock(request)?
                || part.runtime_mut().dispatch_member_clock_face(request)?
                || part.runtime_mut().begin_member_playback(request)?
                || part.runtime_mut().begin_speech_pull(
                    request,
                    host.speech_synthesis.as_ref(),
                    || control.stop_requested(),
                )?
                || part.runtime_mut().complete_portable_host_call(request)?
                || part.runtime_mut().complete_spoken_mask_call(request)?
                || part.runtime_mut().complete_spoken_artifact_call(request)?
                || part
                    .runtime_mut()
                    .complete_pcm_conversion_host_call(request)?
                || host.complete_remote_microphone_host_call(part, request, || {
                    control.stop_requested()
                })?
                || part.runtime_mut().begin_member_whisper_clip(
                    request,
                    host.speech_recognition.as_mut(),
                    || control.stop_requested(),
                )?
                || part.runtime_mut().begin_member_model_stream(
                    request,
                    host.local_model.as_deref_mut(),
                    || control.stop_requested(),
                )?
                || host
                    .complete_remote_voice_host_call(part, request, || control.stop_requested())?
            {
                return Ok(MemberKernelTurn::HostWork);
            }
            return Err(format!(
                "member kernel has no installed provider for {}",
                part.runtime()
                    .host_request_view(request)?
                    .contract_id
                    .as_str()
            ));
        }
        let status = if qualified {
            part.runtime_mut().step_body_time_admitted()?
        } else {
            part.step()?
        };
        Ok(MemberKernelTurn::Scheduler(status))
    }
}
