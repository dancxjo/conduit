//! Shared pull-driven PCM capture across installed kernel entrances.
use crate::hosted_microphone::{
    AlsaMicrophoneAdapter, MicrophoneFailure, MicrophonePcmStream, MicrophoneStreamStatus,
};
use crate::installed_std::InstalledScheduler;
use conduit_audio::PcmFrameHeader;
use conduit_kernel::{
    scheduler::HostCallRequest, BoundedValueRef, HostCallDisposition, HostCallId, HostCallOutcome,
};
use conduit_std_offers::{MICROPHONE_PCM_BLOCK_BYTES, MICROPHONE_PCM_BLOCK_FRAMES};

pub(in crate::installed_std) const RESUME: u8 = 0;
pub(in crate::installed_std) const FINISH: u8 = 1;

use std::time::{Duration, Instant};

pub(in crate::installed_std) struct PcmCapture {
    stream: MicrophonePcmStream,
    pub(in crate::installed_std) pending: Option<HostCallRequest>,
    staged: Option<(HostCallRequest, PcmFrameHeader)>,
    staged_at: Option<Instant>,
    last_acknowledgment: Option<(Instant, Duration)>,
    maximum_ack_wait: Duration,
}

impl PcmCapture {
    pub(in crate::installed_std) fn begin(
        request: HostCallRequest,
        adapter: &mut AlsaMicrophoneAdapter,
        prepared: Option<crate::hosted_microphone::PreparedStandingPcm>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, MicrophoneFailure> {
        let clock = u64::from(request.node.0) + 1;
        let stream = match prepared {
            Some(prepared) => adapter.begin_prepared_standing_pcm(clock, prepared, cancelled)?,
            None if adapter.has_checked_capture_backing() => {
                return Err(MicrophoneFailure::InsufficientBacking);
            }
            None => {
                adapter.begin_standing_pcm_stream(clock, MICROPHONE_PCM_BLOCK_FRAMES, cancelled)?
            }
        };
        Ok(Self {
            stream,
            pending: Some(request),
            staged: None,
            staged_at: None,
            last_acknowledgment: None,
            maximum_ack_wait: Duration::ZERO,
        })
    }

    pub(in crate::installed_std) fn stop_and_reap(&mut self) -> Result<(), String> {
        self.stream
            .stop_and_reap()
            .map_err(|error| error.to_string())
    }

    pub(in crate::installed_std) fn resume(
        &mut self,
        request: HostCallRequest,
        start: Option<HostCallId>,
    ) -> Result<(), String> {
        let header = self.staged_successor(request, start)?;
        if !self.stream.acknowledge(header) {
            return Err("microphone PCM continuation differs from the staged request".into());
        }
        if let Some(staged_at) = self.staged_at.take() {
            let acknowledged_at = Instant::now();
            let wait = acknowledged_at.saturating_duration_since(staged_at);
            self.last_acknowledgment = Some((acknowledged_at, wait));
            self.maximum_ack_wait = self.maximum_ack_wait.max(wait);
        }
        self.staged = None;
        self.pending = Some(request);
        Ok(())
    }

    pub(in crate::installed_std) fn validate_finish(
        &self,
        request: HostCallRequest,
        start: Option<HostCallId>,
    ) -> Result<(), String> {
        self.staged_successor(request, start).map(|_| ())
    }

    fn staged_successor(
        &self,
        request: HostCallRequest,
        start: Option<HostCallId>,
    ) -> Result<PcmFrameHeader, String> {
        let Some((previous, header)) = self.staged else {
            return Err("microphone PCM has no staged block".into());
        };
        if self.pending.is_some()
            || request.node != previous.node
            || (request.call != previous.call
                && !(previous.request.0 == 0 && start == Some(previous.call)))
            || previous.request.0.checked_add(1) != Some(request.request.0)
        {
            return Err("microphone PCM command differs from the staged request".into());
        }
        Ok(header)
    }

    pub(in crate::installed_std) fn poll(
        &mut self,
        scheduler: &mut InstalledScheduler,
        cancelled: bool,
    ) -> Result<Option<(HostCallRequest, HostCallOutcome)>, String> {
        let Some(request) = self.pending else {
            return Ok(None);
        };
        let outcome = match self.stream.poll(cancelled) {
            Ok(MicrophoneStreamStatus::Waiting) => return Ok(None),
            Ok(MicrophoneStreamStatus::Ready(header)) => {
                let mut buffer = [0; MICROPHONE_PCM_BLOCK_BYTES as usize];
                let length = self
                    .stream
                    .write_next(&mut buffer)
                    .map_err(|error| format!("encode microphone PCM block: {error:?}"))?
                    .ok_or("microphone PCM ready without a block")?;
                let value = scheduler
                    .store_host_value(&buffer[..length])
                    .map_err(|error| format!("store microphone PCM block: {error:?}"))?;
                self.pending = None;
                self.staged = Some((request, header));
                self.staged_at = Some(Instant::now());
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(
                        BoundedValueRef::new(value, MICROPHONE_PCM_BLOCK_BYTES)
                            .map_err(|error| format!("bound microphone PCM block: {error:?}"))?,
                    ),
                    failure: None,
                }
            }
            Ok(MicrophoneStreamStatus::Complete) => HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
            Err(error) => {
                if matches!(error, MicrophoneFailure::CaptureDiscontinuity) {
                    let last_wait = self.last_acknowledgment.map(|(_, wait)| wait.as_micros());
                    let last_age = self
                        .last_acknowledgment
                        .map(|(time, _)| time.elapsed().as_micros());
                    eprintln!(
                        "conduit-proof capture-admission-discontinuity request={} \
last_ack_wait_us={last_wait:?} last_ack_age_us={last_age:?} maximum_ack_wait_us={}",
                        request.request.0,
                        self.maximum_ack_wait.as_micros(),
                    );
                }
                super::failure_outcome(error)
            }
        };
        Ok(Some((request, outcome)))
    }
}
