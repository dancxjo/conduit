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

impl AlsaMicrophoneAdapter {
    /// Start an exact finite capture. The caller owns the selected microphone
    /// reservation and supplies the nonzero clock for this capture alone.
    pub fn begin_finite_pcm(
        &mut self,
        clock: u64,
        block_frames: u16,
        cancelled: impl FnMut() -> bool,
    ) -> Result<FiniteMicrophonePcm, MicrophoneFailure> {
        if clock == 0 || !(1..=MAXIMUM_PCM_FRAMES_PER_BLOCK).contains(&block_frames) {
            return Err(MicrophoneFailure::InvalidLimits);
        }
        let expected_bytes = raw_bytes_for_duration(self.limits.capture_milliseconds);
        let pipes = self.begin_capture_pipes(cancelled)?;
        Ok(FiniteMicrophonePcm {
            pipes: Some(pipes),
            failure: None,
            provider_done: false,
            clock,
            block_frames,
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
            self.failure = Some(error.clone());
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
            if let Some(status) = status {
                if !status.success() {
                    return Err(MicrophoneFailure::ProviderLost);
                }
                match pipes.audio().len() {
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
        let available = pipes.audio().len() - self.consumed_bytes;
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
        let end = self.consumed_bytes + header.payload_bytes() as usize;
        Some((header, &bytes[self.consumed_bytes..end]))
    }

    /// Accept a block only after the planned consumer takes custody of it.
    pub fn acknowledge(&mut self, header: PcmFrameHeader) -> bool {
        if self.ready != Some(header) {
            return false;
        }
        self.consumed_bytes += header.payload_bytes() as usize;
        self.ready = None;
        true
    }
}
