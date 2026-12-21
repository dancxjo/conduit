//! Complete PCM blocks from one explicitly selected finite capture.
use super::*;
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, MAXIMUM_PCM_FRAMES_PER_BLOCK,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicrophonePcmPoll {
    Waiting,
    Ready(PcmFrameHeader),
    Complete,
}

pub struct FiniteMicrophonePcm {
    pipes: Option<provider_io::CapturePipes>,
    failure: Option<MicrophoneFailure>,
    provider_done: bool,
    clock: u64,
    block_frames: u16,
    expected_bytes: usize,
    consumed_bytes: usize,
    ready: Option<PcmFrameHeader>,
}

pub struct PreparedMicrophonePcm {
    buffers: provider_io::CaptureBuffers,
    format: AlsaMicrophoneFormat,
    executable_sha256: String,
    selection: AlsaMicrophoneObservation,
    limits: MicrophoneLimits,
    clock: u64,
    block_frames: u16,
}

impl AlsaMicrophoneAdapter {
    fn pcm_window(&self, frames: u16) -> usize {
        raw_bytes_for_duration(self.limits.capture_milliseconds)
            .min(usize::from(frames) * usize::from(CHANNELS) * usize::from(BYTES_PER_SAMPLE))
    }

    pub(crate) fn finite_pcm_buffer_bytes(&self) -> usize {
        self.pcm_window(conduit_std_offers::FINITE_MICROPHONE_PCM_BLOCK_FRAMES)
            + MAXIMUM_DIAGNOSTIC_BYTES
            + self.discovery.executable_sha256.len()
            + self.selection.card_id.len()
            + self.selection.card_name.len()
            + self.selection.device_name.len()
            + self.selection.base_identity.len()
    }

    /// Prepare one exact finite capture and allocate its bounded pipe storage.
    /// The caller supplies a nonzero clock identity for this capture alone.
    pub fn prepare_finite_pcm(
        &self,
        clock: u64,
        block_frames: u16,
    ) -> Result<PreparedMicrophonePcm, MicrophoneFailure> {
        if clock == 0 || !(1..=MAXIMUM_PCM_FRAMES_PER_BLOCK).contains(&block_frames) {
            return Err(MicrophoneFailure::InvalidLimits);
        }
        Ok(PreparedMicrophonePcm {
            buffers: provider_io::CaptureBuffers::prepare_window(
                raw_bytes_for_duration(self.limits.capture_milliseconds),
                MAXIMUM_DIAGNOSTIC_BYTES,
                self.pcm_window(block_frames),
            )?,
            format: self.format,
            executable_sha256: self.discovery.executable_sha256.clone(),
            selection: self.selection.clone(),
            limits: self.limits,
            clock,
            block_frames,
        })
    }

    /// Start the prepared capture with the selected microphone reserved.
    pub fn begin_finite_pcm(
        &mut self,
        prepared: PreparedMicrophonePcm,
        cancelled: impl FnMut() -> bool,
    ) -> Result<FiniteMicrophonePcm, MicrophoneFailure> {
        if prepared.format != self.format
            || prepared.executable_sha256 != self.discovery.executable_sha256
            || prepared.selection != self.selection
            || prepared.limits != self.limits
        {
            return Err(MicrophoneFailure::SelectionDrift);
        }
        let expected_bytes = raw_bytes_for_duration(prepared.limits.capture_milliseconds);
        let pipes = self.begin_capture_pipes(prepared.buffers, cancelled)?;
        Ok(FiniteMicrophonePcm {
            pipes: Some(pipes),
            failure: None,
            provider_done: false,
            clock: prepared.clock,
            block_frames: prepared.block_frames,
            expected_bytes,
            consumed_bytes: 0,
            ready: None,
        })
    }
}

impl FiniteMicrophonePcm {
    /// Poll the provider without waiting for bytes or holding up the caller.
    /// Retain the exact offered block until the caller acknowledges it.
    pub fn poll(
        &mut self,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<MicrophonePcmPoll, MicrophoneFailure> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        let result = self.poll_capture(&mut cancelled);
        if let Err(error) = &result {
            self.failure = Some(*error);
            self.ready = None;
            self.pipes = None;
        }
        result
    }

    fn poll_capture(
        &mut self,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<MicrophonePcmPoll, MicrophoneFailure> {
        let Some(pipes) = &mut self.pipes else {
            return Ok(MicrophonePcmPoll::Complete);
        };
        if cancelled() {
            return Err(MicrophoneFailure::Cancelled);
        }
        if !self.provider_done {
            let status = pipes.poll(cancelled)?;
            if pipes
                .diagnostics()
                .windows(b"rate is not accurate".len())
                .any(|diagnostic| diagnostic == b"rate is not accurate")
            {
                return Err(MicrophoneFailure::InexactFormat);
            }
            if pipes.failed_after_diagnostics() {
                return Err(MicrophoneFailure::ProviderLost);
            }
            if status.is_some() {
                match self.consumed_bytes + pipes.audio().len() {
                    0 => return Err(MicrophoneFailure::EmptyCapture),
                    bytes if bytes != self.expected_bytes => {
                        return Err(MicrophoneFailure::ShortCapture);
                    }
                    _ => self.provider_done = true,
                }
            }
        }
        if let Some(header) = self.ready {
            return Ok(MicrophonePcmPoll::Ready(header));
        }
        let width = usize::from(BYTES_PER_SAMPLE) * usize::from(CHANNELS);
        let block_bytes = usize::from(self.block_frames) * width;
        let available = pipes.audio().len();
        if self.provider_done && available == 0 {
            self.pipes = None;
            return Ok(MicrophonePcmPoll::Complete);
        }
        if available < block_bytes && !self.provider_done {
            return Ok(MicrophonePcmPoll::Waiting);
        }
        let count = (available.min(block_bytes) / width) as u16;
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            SAMPLE_RATE_HZ,
            PcmChannelLayout::Mono,
            count,
            self.clock,
            (self.consumed_bytes / width) as u64,
            false,
        )
        .map_err(|_| MicrophoneFailure::ReadFailed)?;
        self.ready = Some(header);
        Ok(MicrophonePcmPoll::Ready(header))
    }

    pub fn pending(&self) -> Option<(PcmFrameHeader, &[u8])> {
        let header = self.ready?;
        let bytes = self.pipes.as_ref()?.audio();
        Some((header, bytes))
    }

    /// Accept a block only after the planned consumer takes custody of it.
    pub fn acknowledge(&mut self, header: PcmFrameHeader) -> bool {
        if self.ready != Some(header) {
            return false;
        }
        let Some(pipes) = self.pipes.as_mut() else {
            return false;
        };
        self.consumed_bytes += header.payload_bytes() as usize;
        pipes.release_audio();
        self.ready = None;
        true
    }
}
