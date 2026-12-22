//! Run the selected playback fragment over its one admitted PCM Line.
use super::pete_conversation::{PeteAudioOutcome, PeteCancellation};
use super::pete_conversation_line::{
    connect, poll_receive, receive, send, PeteRunTiming, MAXIMUM_FRAME_BYTES,
};
use crate::{
    hosted_audio::{PlaybackLifecycle, PlaybackReport},
    AdmittedRemoteFragment, RemoteSignRetention, StdHost,
};
use conduit_core::PlanFragment;
use conduit_kernel::{scheduler::RemoteIngressOutcome, KernelEventKind};
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_wire::{SessionMessage, SessionTerminalDisposition};
use std::{net::SocketAddr, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetePlaybackEvent {
    Ready,
    FirstCommit,
    BurstsDrained { total: u32 },
}

#[derive(Debug, Clone)]
pub struct PetePlaybackReceipt {
    pub report: PlaybackReport,
    pub drained_bursts: u32,
}

impl StdHost {
    /// Receive one admitted PCM Flow, drain the selected speaker, and release
    /// the fragment. The observer receives readiness and the first committed audio.
    pub fn run_pete_playback_fragment(
        &mut self,
        plan: &PlanFragment,
        peer: SocketAddr,
        timeout: Duration,
        retention: RemoteSignRetention,
        cancelled: impl Fn() -> bool,
        observe: impl FnMut(PetePlaybackEvent) -> Result<(), String>,
    ) -> Result<PlaybackReport, String> {
        match self
            .run_pete_playback_with_receipt(plan, peer, timeout, retention, cancelled, observe)?
        {
            PeteAudioOutcome::Completed(receipt) => Ok(receipt.report),
            PeteAudioOutcome::Cancelled {
                by: PeteCancellation::Local,
                ..
            } => Err("Pete playback stopped before the selected speaker drained".into()),
            PeteAudioOutcome::Cancelled {
                by: PeteCancellation::Peer,
                ..
            } => Err("Pete playback peer cancelled the Play".into()),
        }
    }

    pub fn run_pete_playback_with_receipt(
        &mut self,
        plan: &PlanFragment,
        peer: SocketAddr,
        timeout: Duration,
        retention: RemoteSignRetention,
        cancelled: impl Fn() -> bool,
        observe: impl FnMut(PetePlaybackEvent) -> Result<(), String>,
    ) -> Result<PeteAudioOutcome<PetePlaybackReceipt>, String> {
        if timeout.is_zero() || cancelled() {
            return Err("Pete playback is cancelled or has no time budget".into());
        }
        if plan.placements.len() != 2
            || !plan
                .placements
                .iter()
                .any(|gear| gear.kind_id.as_str() == "audio/play")
            || !plan
                .placements
                .iter()
                .any(|gear| gear.kind_id.as_str() == "audio/convert-pcm-stream")
        {
            return Err(
                "Pete playback fragment requires only PCM conversion and the speaker".into(),
            );
        }
        let mut fragment = self.prepare_remote_fragment_with_retention(plan, retention)?;
        let result = run(
            &mut fragment,
            peer,
            PeteRunTiming::new(timeout, plan.completion_policy),
            cancelled,
            observe,
        );
        if result.is_err() {
            let _ = fragment.cancel();
        }
        let release = self.release_remote_fragment(fragment);
        match (result, release) {
            (Ok(report), Ok(())) => Ok(report),
            (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
            (Err(error), Err(cleanup)) => Err(format!("{error}; release Pete playback: {cleanup}")),
        }
    }
}

fn run(
    fragment: &mut AdmittedRemoteFragment,
    peer: SocketAddr,
    timing: PeteRunTiming,
    cancelled: impl Fn() -> bool,
    mut observe: impl FnMut(PetePlaybackEvent) -> Result<(), String>,
) -> Result<PeteAudioOutcome<PetePlaybackReceipt>, String> {
    let (endpoint, mut line) =
        connect(fragment, peer, timing.startup, RemoteCordDirection::Ingress)?;
    let mut wire = [0; MAXIMUM_FRAME_BYTES as usize];
    if !matches!(
        receive(fragment, endpoint, &mut line, &mut wire)?,
        SessionMessage::Hello(_)
    ) {
        return Err("Pete playback peer did not provide the exact Line identity".into());
    }
    send(fragment, endpoint, &mut line, None, &mut wire)?;
    if receive(fragment, endpoint, &mut line, &mut wire)? != SessionMessage::Ready {
        return Err("Pete playback peer did not become ready".into());
    }
    send(
        fragment,
        endpoint,
        &mut line,
        Some(SessionMessage::Ready),
        &mut wire,
    )?;

    observe(PetePlaybackEvent::Ready)?;
    let mut accepted = 0;
    let mut committed = false;
    let mut drained_bursts = 0;
    let terminal = loop {
        if cancelled() {
            return cancelled_playback(fragment, PeteCancellation::Local);
        }
        check_time(timing)?;
        let lifecycle = fragment.single_playback_lifecycle();
        if !committed
            && matches!(
                lifecycle,
                Some(
                    PlaybackLifecycle::FirstFrameCommitted
                        | PlaybackLifecycle::Active
                        | PlaybackLifecycle::Drained
                )
            )
        {
            observe(PetePlaybackEvent::FirstCommit)?;
            committed = true;
        }
        let drained = fragment.single_playback_drained_bursts();
        if drained > drained_bursts {
            observe(PetePlaybackEvent::BurstsDrained { total: drained })?;
            drained_bursts = drained;
        }
        let Some(message) = poll_receive(fragment, endpoint, &mut line, &mut wire)? else {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        };
        match message {
            SessionMessage::Cancelled { .. } => {
                return cancelled_playback(fragment, PeteCancellation::Peer);
            }
            SessionMessage::Failed { code } => {
                return Err(format!(
                    "Pete cognition failed during playback (Line code {code})"
                ))
            }
            SessionMessage::Offered { sequence, payload } if sequence == accepted => {
                let admitted = fragment.admit_ingress(endpoint, sequence, payload)?;
                match admitted {
                    RemoteIngressOutcome::Accepted { .. } => {
                        send(
                            fragment,
                            endpoint,
                            &mut line,
                            Some(SessionMessage::Accepted { sequence }),
                            &mut wire,
                        )?;
                        send(
                            fragment,
                            endpoint,
                            &mut line,
                            Some(SessionMessage::Delivered { sequence }),
                            &mut wire,
                        )?;
                        accepted += 1;
                    }
                    RemoteIngressOutcome::Full { .. } => {
                        send(
                            fragment,
                            endpoint,
                            &mut line,
                            Some(SessionMessage::Pressure { sequence }),
                            &mut wire,
                        )?;
                    }
                }
                for _ in 0..12 {
                    step_playback(fragment)?;
                }
            }
            SessionMessage::InputClosed { final_sequence } if final_sequence == accepted => {
                fragment.close_ingress(endpoint)?;
                let terminal = SessionMessage::Terminal {
                    disposition: SessionTerminalDisposition::Completed,
                    final_sequence,
                };
                if receive(fragment, endpoint, &mut line, &mut wire)? != terminal {
                    return Err("Pete playback peer disagreed about terminal delivery".into());
                }
                break terminal;
            }
            _ => return Err("Pete playback received an unexpected PCM Line message".into()),
        }
    };
    while fragment.single_playback_lifecycle() != Some(PlaybackLifecycle::StoppedClosed) {
        if cancelled() {
            return cancelled_playback(fragment, PeteCancellation::Local);
        }
        check_time(timing)?;
        step_playback(fragment)?;
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut reports = fragment.playback_reports();
    let report = reports
        .pop()
        .ok_or("Pete playback lost the selected speaker report")?;
    if !committed && report.metrics.frames_committed > 0 {
        observe(PetePlaybackEvent::FirstCommit)?;
    }
    send(fragment, endpoint, &mut line, Some(terminal), &mut wire)?;
    Ok(PeteAudioOutcome::Completed(PetePlaybackReceipt {
        report,
        drained_bursts: fragment.single_playback_drained_bursts(),
    }))
}

fn cancelled_playback(
    fragment: &mut AdmittedRemoteFragment,
    by: PeteCancellation,
) -> Result<PeteAudioOutcome<PetePlaybackReceipt>, String> {
    fragment.cancel()?;
    let drained_bursts = fragment.single_playback_drained_bursts();
    let report = fragment
        .retire_playback_reports()?
        .pop()
        .ok_or("Pete playback lost the selected speaker report on cancellation")?;
    Ok(PeteAudioOutcome::Cancelled {
        by,
        delivered: PetePlaybackReceipt {
            report,
            drained_bursts,
        },
    })
}

fn check_time(timing: PeteRunTiming) -> Result<(), String> {
    if timing.expired() {
        return Err("Pete playback stopped before the selected speaker drained".into());
    }
    Ok(())
}

fn step_playback(fragment: &mut AdmittedRemoteFragment) -> Result<(), String> {
    let status = fragment.step()?;
    while let Some(request) = fragment.next_host_request() {
        if !fragment.complete_portable_host_call(request)? {
            return Err("Pete playback fragment requested an unsupported Host Call".into());
        }
    }
    if matches!(
        status,
        conduit_kernel::scheduler::SchedulerStatus::Drained
            | conduit_kernel::scheduler::SchedulerStatus::Cancelled
    ) && fragment
        .kernel_signs()
        .events()
        .any(|event| event.kind == KernelEventKind::BackFailed)
    {
        return Err("Pete selected playback failed".into());
    }
    Ok(())
}
