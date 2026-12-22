//! Run the selected microphone fragment over its one admitted PCM Line.
use super::pete_conversation::{PeteAudioOutcome, PeteCancellation};
use super::pete_conversation_line::{connect, receive, send, PeteRunTiming, MAXIMUM_FRAME_BYTES};
use crate::{AdmittedRemoteFragment, RemoteSignRetention, StdHost};
use conduit_core::PlanFragment;
use conduit_kernel::{KernelEventKind, RemoteTerminalDisposition};
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_wire::{SessionMessage, SessionTerminalDisposition};
use std::{net::SocketAddr, time::Duration};

impl StdHost {
    /// Drive a previously selected capture fragment and release it on every exit.
    /// The caller supplies the selected peer locator and the cancellation source.
    pub fn run_pete_capture_fragment(
        &mut self,
        plan: &PlanFragment,
        peer: SocketAddr,
        timeout: Duration,
        retention: RemoteSignRetention,
        cancelled: impl Fn() -> bool,
    ) -> Result<u64, String> {
        match self.run_pete_capture_with_receipt(plan, peer, timeout, retention, cancelled)? {
            PeteAudioOutcome::Completed(count) => Ok(count),
            PeteAudioOutcome::Cancelled {
                by: PeteCancellation::Local,
                ..
            } => Err("Pete capture was cancelled".into()),
            PeteAudioOutcome::Cancelled {
                by: PeteCancellation::Peer,
                ..
            } => Err("Pete cognition cancelled capture".into()),
        }
    }

    pub fn run_pete_capture_with_receipt(
        &mut self,
        plan: &PlanFragment,
        peer: SocketAddr,
        timeout: Duration,
        retention: RemoteSignRetention,
        cancelled: impl Fn() -> bool,
    ) -> Result<PeteAudioOutcome<u64>, String> {
        if timeout.is_zero() || cancelled() {
            return Err("Pete capture is cancelled or has no time budget".into());
        }
        let Some(capture) = plan.placements.iter().find(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::MICROPHONE_PCM_IMPLEMENTATION
        }) else {
            return Err("Pete capture fragment has no selected microphone PCM Back".into());
        };
        if plan.placements.len() != 2
            || plan.placements.iter().any(|placement| {
                placement.placement_id != capture.placement_id
                    && placement.kind_id.as_str() != conduit_text::TEXT_LITERAL_KIND
            })
        {
            return Err("Pete capture fragment requires only a microphone and its trigger".into());
        }
        let mut fragment = self.prepare_remote_fragment_with_retention(plan, retention)?;
        let result = run(
            self,
            &mut fragment,
            peer,
            PeteRunTiming::new(timeout, plan.completion_policy),
            &cancelled,
        );
        let result = if matches!(result, Ok(PeteAudioOutcome::Cancelled { .. })) {
            result.and_then(|outcome| fragment.cancel().map(|()| outcome))
        } else {
            if result.is_err() {
                let _ = fragment.cancel();
            }
            result
        };
        let release = self.release_remote_fragment(fragment);
        match (result, release) {
            (Ok(count), Ok(())) => Ok(count),
            (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
            (Err(error), Err(cleanup)) => Err(format!("{error}; release Pete capture: {cleanup}")),
        }
    }
}

fn run(
    host: &mut StdHost,
    fragment: &mut AdmittedRemoteFragment,
    peer: SocketAddr,
    timing: PeteRunTiming,
    cancelled: &impl Fn() -> bool,
) -> Result<PeteAudioOutcome<u64>, String> {
    let (endpoint, mut line) =
        connect(fragment, peer, timing.startup, RemoteCordDirection::Egress)?;
    let mut wire = [0; MAXIMUM_FRAME_BYTES as usize];
    send(fragment, endpoint, &mut line, None, &mut wire)?;
    if !matches!(
        receive(fragment, endpoint, &mut line, &mut wire)?,
        SessionMessage::Hello(_)
    ) {
        return Err("Pete capture peer did not acknowledge the exact Line identity".into());
    }
    send(
        fragment,
        endpoint,
        &mut line,
        Some(SessionMessage::Ready),
        &mut wire,
    )?;
    if receive(fragment, endpoint, &mut line, &mut wire)? != SessionMessage::Ready {
        return Err("Pete capture peer did not become ready".into());
    }

    let mut delivered = 0;
    loop {
        if cancelled() {
            send(
                fragment,
                endpoint,
                &mut line,
                Some(SessionMessage::Cancelled { code: 1 }),
                &mut wire,
            )?;
            return Ok(PeteAudioOutcome::Cancelled {
                by: PeteCancellation::Local,
                delivered,
            });
        }
        if timing.expired() {
            return Err("Pete capture stopped before normal closure".into());
        }
        fragment.step()?;
        host.poll_remote_microphone_host_call(fragment, cancelled)?;
        while let Some(request) = fragment.next_host_request() {
            if !host.begin_remote_microphone_host_call(fragment, request, cancelled)?
                && !fragment.complete_portable_host_call(request)?
            {
                return Err("Pete capture fragment requested an unsupported Host Call".into());
            }
        }
        if let Some(value) = fragment.next_egress(endpoint)? {
            let sequence = value.sequence;
            if sequence != delivered {
                return Err("Pete capture egress sequence differs from delivery history".into());
            }
            send(
                fragment,
                endpoint,
                &mut line,
                Some(SessionMessage::Offered {
                    sequence,
                    payload: &value.bytes,
                }),
                &mut wire,
            )?;
            match receive(fragment, endpoint, &mut line, &mut wire)? {
                SessionMessage::Accepted { sequence: actual } if actual == sequence => {}
                SessionMessage::Cancelled { .. } => {
                    return Ok(PeteAudioOutcome::Cancelled {
                        by: PeteCancellation::Peer,
                        delivered,
                    });
                }
                SessionMessage::Failed { code } => {
                    return Err(format!(
                        "Pete cognition failed during capture (Line code {code})"
                    ))
                }
                SessionMessage::Pressure { sequence: actual } if actual == sequence => {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                _ => return Err("Pete capture peer did not accept the offered PCM block".into()),
            }
            fragment.accept_egress(&value)?;
            match receive(fragment, endpoint, &mut line, &mut wire)? {
                SessionMessage::Delivered { sequence: actual } if actual == sequence => {}
                SessionMessage::Cancelled { .. } => {
                    return Ok(PeteAudioOutcome::Cancelled {
                        by: PeteCancellation::Peer,
                        delivered,
                    });
                }
                SessionMessage::Failed { code } => {
                    return Err(format!(
                        "Pete cognition failed during capture (Line code {code})"
                    ))
                }
                _ => return Err("Pete capture peer did not confirm PCM delivery".into()),
            }
            fragment.deliver_egress(&value)?;
            delivered += 1;
        }
        match fragment.egress_terminal_disposition(endpoint)? {
            Some(RemoteTerminalDisposition::NormalClose) => break,
            Some(RemoteTerminalDisposition::Abnormal) => {
                return Err("Pete capture ended abnormally".into())
            }
            None => {}
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    if fragment
        .kernel_signs()
        .events()
        .any(|event| event.kind == KernelEventKind::BackFailed)
    {
        return Err("Pete capture failed before normal closure".into());
    }
    let terminal = SessionMessage::Terminal {
        disposition: SessionTerminalDisposition::Completed,
        final_sequence: delivered,
    };
    send(
        fragment,
        endpoint,
        &mut line,
        Some(SessionMessage::InputClosed {
            final_sequence: delivered,
        }),
        &mut wire,
    )?;
    send(fragment, endpoint, &mut line, Some(terminal), &mut wire)?;
    if receive(fragment, endpoint, &mut line, &mut wire)? != terminal {
        return Err("Pete capture peer disagreed about terminal delivery".into());
    }
    Ok(PeteAudioOutcome::Completed(delivered))
}
