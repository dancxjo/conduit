//! Shared pull-driven PCM capture across installed kernel entrances.
use crate::hosted_microphone::{
    AlsaMicrophoneAdapter, MicrophoneFailure, MicrophonePcmStream, MicrophoneStreamStatus,
};
use crate::installed_std::{microphone_pcm_back::CaptureStart, InstalledScheduler};
use conduit_audio::PcmFrameHeader;
use conduit_kernel::{
    scheduler::HostCallRequest, BoundedValueRef, HostCallDisposition, HostCallOutcome,
};
use conduit_std_offers::{MICROPHONE_PCM_BLOCK_BYTES, MICROPHONE_PCM_BLOCK_FRAMES};

pub(in crate::installed_std) struct PcmCapture {
    stream: MicrophonePcmStream,
    pub(in crate::installed_std) pending: Option<HostCallRequest>,
    staged: Option<(HostCallRequest, PcmFrameHeader)>,
}

impl PcmCapture {
    pub(in crate::installed_std) fn begin(
        request: HostCallRequest,
        adapter: &mut AlsaMicrophoneAdapter,
        start: CaptureStart,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, MicrophoneFailure> {
        let clock = (u64::from(start.window) << 32) + u64::from(request.node.0) + 1;
        let mut stream = match start.millis {
            Some(duration) => {
                if adapter.limits().timeout <= std::time::Duration::from_millis(u64::from(duration))
                {
                    return Err(MicrophoneFailure::InvalidLimits);
                }
                adapter.begin_pcm_stream_for(
                    clock,
                    MICROPHONE_PCM_BLOCK_FRAMES,
                    duration,
                    cancelled,
                )?
            }
            None => {
                adapter.begin_standing_pcm_stream(clock, MICROPHONE_PCM_BLOCK_FRAMES, cancelled)?
            }
        };
        if start.window > 0 {
            stream.mark_initial_gap();
        }
        Ok(Self {
            stream,
            pending: Some(request),
            staged: None,
        })
    }

    pub(in crate::installed_std) fn resume(
        &mut self,
        request: HostCallRequest,
    ) -> Result<(), String> {
        let Some((previous, header)) = self.staged else {
            return Err("microphone PCM has no block to acknowledge".into());
        };
        if self.pending.is_some()
            || request.node != previous.node
            || request.call != previous.call
            || previous.request.0.checked_add(1) != Some(request.request.0)
            || !self.stream.acknowledge(header)
        {
            return Err("microphone PCM continuation differs from the staged request".into());
        }
        self.staged = None;
        self.pending = Some(request);
        Ok(())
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
            Err(error) => super::failure_outcome(error),
        };
        Ok(Some((request, outcome)))
    }
}
