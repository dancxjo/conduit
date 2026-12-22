//! Drive the dedicated Pete conversation fragment between its two PCM Lines.
use super::pete_conversation_line::{
    poll_receive, receive, send, PeteRunTiming, MAXIMUM_FRAME_BYTES,
};
use crate::{
    installed_std::RemoteLocalGeneration,
    websocket::{NativeWebSocketError, NativeWebSocketLine, NativeWebSocketListener},
    AdmittedRemoteFragment, RemoteSignRetention, StdHost,
};
use conduit_core::PlanFragment;
use conduit_kernel::{
    scheduler::RemoteIngressOutcome, KernelEventKind, RemoteEndpointId, RemoteTerminalDisposition,
};
use conduit_plan_lowering::lowering::RemoteCordDirection::{Egress, Ingress};
use conduit_wire::{SessionMessage, SessionTerminalDisposition};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeteCognitionTransfer {
    pub capture_blocks: u64,
    pub capture_blocks_during_generation: u64,
    pub reply_blocks: u64,
    pub reply_blocks_before_capture_close: u64,
    pub completed_replies: u64,
    pub cancelled: bool,
}

impl StdHost {
    /// Serve one verified conversation fragment using already selected providers.
    /// Bind the listener after provider preparation, then admit the expected peer.
    pub fn run_pete_cognition_fragment(
        &mut self,
        plan: &PlanFragment,
        bind_listener: impl FnOnce() -> Result<NativeWebSocketListener, String>,
        timeout: Duration,
        retention: RemoteSignRetention,
        cancelled: impl Fn() -> bool,
        listening: impl FnOnce() -> Result<(), String>,
    ) -> Result<PeteCognitionTransfer, String> {
        const KINDS: [&str; 9] = [
            "body/conversation-context",
            "speech/endpoint-windows",
            "body/chat-prompt",
            "speech/recognize-windows",
            "speech/commit-recognized-turn",
            conduit_tongues::ADDRESSED_TURN_TO_TEXT_KIND,
            "speech/synthesize-stream",
            conduit_ai::LLM_STREAM_REPLIES_KIND,
            conduit_tongues::SPEECH_REPLY_STREAM_COMMIT_KIND,
        ];
        if timeout.is_zero() || cancelled() {
            return Err("Pete cognition is cancelled or has no time budget".into());
        }
        let has_kind = |kind| {
            plan.placements
                .iter()
                .any(|gear| gear.kind_id.as_str() == kind)
        };
        if plan.placements.len() != KINDS.len() || !KINDS.into_iter().all(has_kind) {
            return Err("Pete cognition fragment does not match its authored stage".into());
        }
        let mut fragment = self.prepare_remote_fragment_with_retention(plan, retention)?;
        let mut adapter = self.local_model.take();
        let result = (|| {
            let mut generation =
                fragment.prepare_remote_local_generation(adapter.as_deref_mut())?;
            if cancelled() {
                return Err("Pete cognition was cancelled during preparation".into());
            }
            let listener = bind_listener()?;
            run(
                self,
                &mut fragment,
                &mut generation,
                listener,
                PeteRunTiming::new(timeout, plan.completion_policy),
                cancelled,
                listening,
            )
        })();
        self.local_model = adapter;
        if result.is_err() {
            let _ = fragment.cancel();
        }
        let release = self.release_remote_fragment(fragment);
        match (result, release) {
            (Ok(report), Ok(())) => Ok(report),
            (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
            (Err(error), Err(cleanup)) => {
                Err(format!("{error}; release Pete cognition: {cleanup}"))
            }
        }
    }
}

fn run(
    host: &mut StdHost,
    fragment: &mut AdmittedRemoteFragment,
    generation: &mut RemoteLocalGeneration<'_>,
    listener: NativeWebSocketListener,
    timing: PeteRunTiming,
    cancelled: impl Fn() -> bool,
    listening: impl FnOnce() -> Result<(), String>,
) -> Result<PeteCognitionTransfer, String> {
    let (input, output) = endpoints(fragment)?;
    listening()?;
    let mut speaker = accept_peer(
        &listener,
        timing.startup.min(Duration::from_secs(60)),
        "playback",
        &cancelled,
    )?;
    let mut wire = [0; MAXIMUM_FRAME_BYTES as usize];
    send(fragment, output, &mut speaker, None, &mut wire)?;
    if !matches!(
        receive(fragment, output, &mut speaker, &mut wire)?,
        SessionMessage::Hello(_)
    ) {
        return Err("Pete playback peer did not acknowledge its Line identity".into());
    }
    send(
        fragment,
        output,
        &mut speaker,
        Some(SessionMessage::Ready),
        &mut wire,
    )?;
    if receive(fragment, output, &mut speaker, &mut wire)? != SessionMessage::Ready {
        return Err("Pete playback peer did not become ready".into());
    }

    let mut microphone = accept_peer(
        &listener,
        timing.startup_remaining().min(Duration::from_secs(30)),
        "capture",
        &cancelled,
    )?;
    drop(listener);
    if !matches!(
        receive(fragment, input, &mut microphone, &mut wire)?,
        SessionMessage::Hello(_)
    ) {
        return Err("Pete capture peer did not provide its Line identity".into());
    }
    send(fragment, input, &mut microphone, None, &mut wire)?;
    if receive(fragment, input, &mut microphone, &mut wire)? != SessionMessage::Ready {
        return Err("Pete capture peer did not become ready".into());
    }
    send(
        fragment,
        input,
        &mut microphone,
        Some(SessionMessage::Ready),
        &mut wire,
    )?;
    let mut report = PeteCognitionTransfer {
        capture_blocks: 0,
        capture_blocks_during_generation: 0,
        reply_blocks: 0,
        reply_blocks_before_capture_close: 0,
        completed_replies: 0,
        cancelled: false,
    };
    let mut capture_closed = false;
    let mut last_capture = Instant::now();
    let transfer = (|| -> Result<(), String> {
        loop {
            if cancelled() {
                let stop = Some(SessionMessage::Cancelled { code: 1 });
                let _ = send(fragment, output, &mut speaker, stop, &mut wire);
                if !capture_closed {
                    let _ = send(fragment, input, &mut microphone, stop, &mut wire);
                }
                fragment.cancel()?;
                report.cancelled = true;
                break;
            }
            if timing.expired() {
                return Err("Pete cognition stopped before both Lines closed".into());
            }
            if !capture_closed && last_capture.elapsed() >= Duration::from_secs(15) {
                return Err("Pete cognition lost progress on the capture Line".into());
            }
            let mut transferred = false;
            if !capture_closed {
                match poll_receive(fragment, input, &mut microphone, &mut wire)? {
                    Some(SessionMessage::Offered { sequence, payload })
                        if sequence == report.capture_blocks =>
                    {
                        let admitted = fragment.admit_ingress(input, sequence, payload)?;
                        match admitted {
                            RemoteIngressOutcome::Accepted { .. } => {
                                send(
                                    fragment,
                                    input,
                                    &mut microphone,
                                    Some(SessionMessage::Accepted { sequence }),
                                    &mut wire,
                                )?;
                                send(
                                    fragment,
                                    input,
                                    &mut microphone,
                                    Some(SessionMessage::Delivered { sequence }),
                                    &mut wire,
                                )?;
                                report.capture_blocks += 1;
                                last_capture = Instant::now();
                                transferred = true;
                                if generation.is_pending() {
                                    report.capture_blocks_during_generation += 1;
                                }
                            }
                            RemoteIngressOutcome::Full { .. } => {
                                send(
                                    fragment,
                                    input,
                                    &mut microphone,
                                    Some(SessionMessage::Pressure { sequence }),
                                    &mut wire,
                                )?;
                            }
                        }
                    }
                    Some(SessionMessage::InputClosed { final_sequence })
                        if final_sequence == report.capture_blocks =>
                    {
                        fragment.close_ingress(input)?;
                        let terminal = SessionMessage::Terminal {
                            disposition: SessionTerminalDisposition::Completed,
                            final_sequence,
                        };
                        if receive(fragment, input, &mut microphone, &mut wire)? != terminal {
                            return Err(
                                "Pete capture peer disagreed about terminal delivery".into()
                            );
                        }
                        send(fragment, input, &mut microphone, Some(terminal), &mut wire)?;
                        capture_closed = true;
                    }
                    Some(SessionMessage::Cancelled { code }) => {
                        send(
                            fragment,
                            output,
                            &mut speaker,
                            Some(SessionMessage::Cancelled { code }),
                            &mut wire,
                        )?;
                        fragment.cancel()?;
                        report.cancelled = true;
                        break;
                    }
                    None => {}
                    _ => return Err("Pete cognition received an unexpected capture message".into()),
                }
            }
            fragment.step()?;
            fragment.step()?;
            host.poll_remote_body_conversation_context(fragment)?;
            host.poll_remote_whisper_window(fragment, cancelled())?;
            fragment.poll_remote_local_generation(generation, &cancelled)?;
            while let Some(request) = fragment.next_host_request() {
                if !host.begin_remote_whisper_window(fragment, request, &cancelled)?
                    && !fragment.begin_remote_local_generation(generation, request)?
                    && !host.complete_remote_voice_host_call(fragment, request, &cancelled)?
                    && !fragment.complete_portable_host_call(request)?
                {
                    return Err("Pete cognition fragment requested an unsupported Host Call".into());
                }
            }
            if let Some(value) = fragment.next_egress(output)? {
                let sequence = value.sequence;
                if sequence != report.reply_blocks {
                    return Err("Pete reply sequence differs from delivery history".into());
                }
                send(
                    fragment,
                    output,
                    &mut speaker,
                    Some(SessionMessage::Offered {
                        sequence,
                        payload: &value.bytes,
                    }),
                    &mut wire,
                )?;
                match receive(fragment, output, &mut speaker, &mut wire)? {
                    SessionMessage::Accepted { sequence: actual } if actual == sequence => {}
                    SessionMessage::Pressure { sequence: actual } if actual == sequence => {
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    _ => {
                        return Err(
                            "Pete playback peer did not accept the offered reply block".into()
                        )
                    }
                }
                fragment.accept_egress(&value)?;
                if receive(fragment, output, &mut speaker, &mut wire)?
                    != (SessionMessage::Delivered { sequence })
                {
                    return Err("Pete playback peer did not confirm reply delivery".into());
                }
                fragment.deliver_egress(&value)?;
                report.reply_blocks += 1;
                if !capture_closed {
                    report.reply_blocks_before_capture_close += 1;
                }
                transferred = true;
            }
            match fragment.egress_terminal_disposition(output)? {
                Some(RemoteTerminalDisposition::NormalClose) if capture_closed => break,
                Some(RemoteTerminalDisposition::Abnormal) => {
                    return Err("Pete cognition ended abnormally".into())
                }
                _ => {}
            }
            if !transferred {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(())
    })();
    if let Err(error) = transfer {
        notify_cognition_failure(
            fragment,
            (output, &mut speaker),
            (!capture_closed).then_some((input, &mut microphone)),
            &mut wire,
        );
        return Err(error);
    }
    report.completed_replies = generation.completed_replies();
    if report.cancelled {
        return Ok(report);
    }
    if fragment
        .kernel_signs()
        .events()
        .any(|event| event.kind == KernelEventKind::BackFailed)
    {
        return Err("Pete cognition failed before normal closure".into());
    }
    let final_sequence = report.reply_blocks;
    let terminal = SessionMessage::Terminal {
        disposition: SessionTerminalDisposition::Completed,
        final_sequence,
    };
    send(
        fragment,
        output,
        &mut speaker,
        Some(SessionMessage::InputClosed { final_sequence }),
        &mut wire,
    )?;
    send(fragment, output, &mut speaker, Some(terminal), &mut wire)?;
    if receive(fragment, output, &mut speaker, &mut wire)? != terminal {
        return Err("Pete playback peer disagreed about terminal delivery".into());
    }
    Ok(report)
}

fn notify_cognition_failure(
    fragment: &mut AdmittedRemoteFragment,
    playback: (RemoteEndpointId, &mut NativeWebSocketLine),
    capture: Option<(RemoteEndpointId, &mut NativeWebSocketLine)>,
    wire: &mut [u8],
) {
    let failure = Some(SessionMessage::Failed { code: 1 });
    let _ = send(fragment, playback.0, playback.1, failure, wire);
    if let Some((endpoint, line)) = capture {
        let _ = send(fragment, endpoint, line, failure, wire);
    }
}

fn accept_peer(
    listener: &NativeWebSocketListener,
    timeout: Duration,
    stage: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<NativeWebSocketLine, String> {
    let started = Instant::now();
    loop {
        if cancelled() {
            return Err(format!(
                "Pete cognition cancelled while waiting for the {stage} peer"
            ));
        }
        let remaining = timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err(format!(
                "Pete cognition timed out waiting for the {stage} peer"
            ));
        }
        match listener.accept_with_timeout(remaining.min(Duration::from_millis(50))) {
            Ok(line) => return Ok(line),
            Err(NativeWebSocketError::AcceptDeadline) => {}
            Err(error) => return Err(format!("accept selected Pete {stage} peer: {error:?}")),
        }
    }
}

fn endpoints(
    fragment: &AdmittedRemoteFragment,
) -> Result<(RemoteEndpointId, RemoteEndpointId), String> {
    let mut input = None;
    let mut output = None;
    for session in fragment.sessions().iter() {
        let binding = session.binding();
        let slot = match session.direction {
            Ingress => &mut input,
            Egress => &mut output,
        };
        if binding.value_kind.as_str() != conduit_audio::AUDIO_PCM_INFO_ID
            || binding.attachment.base.as_str() != "conduit.base/websocket-rfc6455@1"
            || binding.attachment.limits.maximum_frame_bytes > MAXIMUM_FRAME_BYTES
            || slot.replace(session.endpoint).is_some()
        {
            return Err(
                "Pete cognition requires exactly one selected PCM WebSocket Line in each direction"
                    .into(),
            );
        }
    }
    Ok((
        input.ok_or("Pete cognition has no capture Line")?,
        output.ok_or("Pete cognition has no playback Line")?,
    ))
}
