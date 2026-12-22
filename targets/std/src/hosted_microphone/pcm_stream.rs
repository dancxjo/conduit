//! Pull-driven PCM from one selected, deadline-bounded capture process.
use super::*;
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, MAXIMUM_PCM_FRAMES_PER_BLOCK,
    PCM_FRAME_HEADER_ENCODED_LEN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicrophoneStreamStatus {
    Waiting,
    Ready(PcmFrameHeader),
    Complete,
}

pub(crate) struct PreparedStandingPcm {
    block_frames: u16,
    lease: crate::kernel_preparation::ImageMemoryLease,
}

pub struct MicrophonePcmStream {
    capture: Option<PendingCapture>,
    failure: Option<MicrophoneFailure>,
    clock: u64,
    block_frames: u16,
    consumed: u64,
    staged: Option<PcmFrameHeader>,
    eof: bool,
    starts_after_gap: bool,
    #[cfg(target_os = "linux")]
    last_capture_poll: Option<std::time::Instant>,
}

impl AlsaMicrophoneAdapter {
    /// Begin one capture on the explicitly selected device and clock. The
    /// caller must hold the capture reservation for this stream's lifetime.
    pub fn begin_pcm_stream(
        &mut self,
        clock: u64,
        block_frames: u16,
        cancelled: impl FnMut() -> bool,
    ) -> Result<MicrophonePcmStream, MicrophoneFailure> {
        self.begin_pcm_stream_for(
            clock,
            block_frames,
            self.limits.capture_milliseconds,
            cancelled,
        )
    }

    pub(crate) fn begin_pcm_stream_for(
        &mut self,
        clock: u64,
        block_frames: u16,
        duration: u32,
        cancelled: impl FnMut() -> bool,
    ) -> Result<MicrophonePcmStream, MicrophoneFailure> {
        if !(1..=MAXIMUM_CAPTURE_MILLISECONDS).contains(&duration) {
            return Err(MicrophoneFailure::InvalidLimits);
        }
        self.open_pcm_stream(clock, block_frames, Some(duration), None, cancelled)
    }

    /// Open PCM until cancellation, provider loss, or the progress deadline.
    /// The caller must retain the selected microphone reservation and poll
    /// until it retires the stream. Each acknowledged block renews the deadline.
    pub fn begin_standing_pcm_stream(
        &mut self,
        clock: u64,
        block_frames: u16,
        cancelled: impl FnMut() -> bool,
    ) -> Result<MicrophonePcmStream, MicrophoneFailure> {
        self.open_pcm_stream(clock, block_frames, None, None, cancelled)
    }

    pub(crate) fn has_checked_capture_backing(&self) -> bool {
        self.image_backing.is_some()
    }

    pub(crate) fn reserve_standing_pcm(
        &self,
        block_frames: u16,
        ledger: &crate::kernel_preparation::KernelResourceLedger,
    ) -> Result<PreparedStandingPcm, MicrophoneFailure> {
        use crate::kernel_preparation::ImageMemoryLease;
        if !(1..=MAXIMUM_PCM_FRAMES_PER_BLOCK).contains(&block_frames) {
            return Err(MicrophoneFailure::InvalidLimits);
        }
        let owner = self
            .image_backing
            .as_ref()
            .ok_or(MicrophoneFailure::InsufficientBacking)?;
        ledger
            .require_input_memory_owner(owner)
            .map_err(|_| MicrophoneFailure::InsufficientBacking)?;
        let bytes = launch::CAPTURE_ADDRESS_SPACE
            + capture_capacity(block_frames)
            + MAXIMUM_DIAGNOSTIC_BYTES
            + launch::CAPTURE_LAUNCH_BACKING
            + ImageMemoryLease::owned_backing_bytes();
        let lease = ledger
            .fund_tick_preparation(bytes)
            .map_err(|_| MicrophoneFailure::InsufficientBacking)?;
        Ok(PreparedStandingPcm {
            block_frames,
            lease,
        })
    }

    pub(crate) fn begin_prepared_standing_pcm(
        &mut self,
        clock: u64,
        prepared: PreparedStandingPcm,
        cancelled: impl FnMut() -> bool,
    ) -> Result<MicrophonePcmStream, MicrophoneFailure> {
        #[cfg(target_os = "linux")]
        if !self
            .image_backing
            .as_ref()
            .is_some_and(|owner| owner.shares_original_counter(&prepared.lease))
        {
            return Err(MicrophoneFailure::InsufficientBacking);
        }
        self.open_pcm_stream(
            clock,
            prepared.block_frames,
            None,
            Some(prepared.lease),
            cancelled,
        )
    }

    fn open_pcm_stream(
        &mut self,
        clock: u64,
        block_frames: u16,
        duration: Option<u32>,
        backing: Option<crate::kernel_preparation::ImageMemoryLease>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<MicrophonePcmStream, MicrophoneFailure> {
        if clock == 0 || !(1..=MAXIMUM_PCM_FRAMES_PER_BLOCK).contains(&block_frames) {
            return Err(MicrophoneFailure::InvalidLimits);
        }
        let capture = self.begin_capture_with_buffer(
            duration,
            capture_capacity(block_frames),
            backing,
            cancelled,
        )?;
        Ok(MicrophonePcmStream {
            capture: Some(capture),
            failure: None,
            clock,
            block_frames,
            consumed: 0,
            staged: None,
            eof: false,
            starts_after_gap: false,
            #[cfg(target_os = "linux")]
            last_capture_poll: None,
        })
    }
}

fn capture_capacity(block_frames: u16) -> usize {
    // Stop reading at one staged block, with at most one extra pipe read.
    usize::from(block_frames) * usize::from(BYTES_PER_SAMPLE) + provider_io::PIPE_READ_BYTES
}

impl MicrophonePcmStream {
    pub(crate) fn stop_and_reap(&mut self) -> Result<(), MicrophoneFailure> {
        if let Some(capture) = self.capture.as_mut() {
            let _ = capture.child.kill();
            capture
                .child
                .wait()
                .map_err(|_| MicrophoneFailure::ProviderLost)?;
        }
        self.capture.take();
        self.staged = None;
        Ok(())
    }

    pub(crate) fn mark_initial_gap(&mut self) {
        self.starts_after_gap = true;
    }

    /// At most one read from each process pipe. A staged block remains
    /// repeatable until its exact downstream admission is acknowledged.
    pub fn poll(&mut self, cancelled: bool) -> Result<MicrophoneStreamStatus, MicrophoneFailure> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        if cancelled {
            self.retire(MicrophoneFailure::Cancelled);
            return Err(MicrophoneFailure::Cancelled);
        }
        let result = self.advance();
        if let Err(error) = result {
            self.retire(error);
        }
        result
    }

    fn advance(&mut self) -> Result<MicrophoneStreamStatus, MicrophoneFailure> {
        let Some(capture) = self.capture.as_mut() else {
            return Ok(MicrophoneStreamStatus::Complete);
        };
        let block_bytes = usize::from(self.block_frames) * usize::from(BYTES_PER_SAMPLE);
        if !self.eof {
            #[cfg(target_os = "linux")]
            let previous_poll = self.last_capture_poll.replace(std::time::Instant::now());
            let read_audio = self.staged.is_none() && capture.pipes.audio().len() < block_bytes;
            let status = capture
                .pipes
                .poll_capture_progress(&mut capture.child, read_audio)?;
            let diagnostics = provider_io::validate_capture_diagnostics(capture.pipes.diagnostics());
            #[cfg(target_os = "linux")]
            if matches!(diagnostics, Err(MicrophoneFailure::CaptureDiscontinuity)) {
                eprintln!(
                    "conduit-proof capture-discontinuity clock={} consumed_bytes={} buffered_bytes={} block_staged={} pipe_pending_and_capacity={:?} since_previous_poll_us={:?}",
                    self.clock,
                    self.consumed,
                    capture.pipes.audio().len(),
                    self.staged.is_some(),
                    capture.pipes.audio_pipe_pressure(),
                    previous_poll.map(|poll| poll.elapsed().as_micros()),
                );
            }
            diagnostics?;
            if let Some(maximum) = capture.maximum_audio_bytes {
                let total_bytes = self.consumed + capture.pipes.audio().len() as u64;
                if total_bytes > maximum as u64 {
                    return Err(MicrophoneFailure::OutputOverflow);
                }
                if let Some(status) = status {
                    if !status.success() {
                        return Err(MicrophoneFailure::ProviderLost);
                    }
                    if total_bytes != maximum as u64 {
                        return Err(MicrophoneFailure::ShortCapture);
                    }
                    self.eof = true;
                }
            } else if status.is_some() {
                return Err(MicrophoneFailure::ProviderLost);
            }
        }
        if let Some(header) = self.staged {
            return Ok(MicrophoneStreamStatus::Ready(header));
        }
        let remaining = capture.pipes.audio().len();
        if self.eof && remaining == 0 {
            self.capture.take();
            return Ok(MicrophoneStreamStatus::Complete);
        }
        if !self.eof && remaining < block_bytes {
            return Ok(MicrophoneStreamStatus::Waiting);
        }
        let frame_count = (remaining.min(block_bytes) / usize::from(BYTES_PER_SAMPLE)) as u16;
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            SAMPLE_RATE_HZ,
            PcmChannelLayout::Mono,
            frame_count,
            self.clock,
            self.consumed / u64::from(BYTES_PER_SAMPLE),
            self.starts_after_gap && self.consumed == 0,
        )
        .map_err(|_| MicrophoneFailure::InexactFormat)?;
        self.staged = Some(header);
        Ok(MicrophoneStreamStatus::Ready(header))
    }

    pub fn write_next(&self, output: &mut [u8]) -> Result<Option<usize>, MicrophoneFailure> {
        let Some(header) = self.staged else {
            return Ok(None);
        };
        let payload_bytes = header.payload_bytes() as usize;
        let length = PCM_FRAME_HEADER_ENCODED_LEN + payload_bytes;
        let frame = output
            .get_mut(..length)
            .ok_or(MicrophoneFailure::OutputOverflow)?;
        let (prefix, payload) = frame.split_at_mut(PCM_FRAME_HEADER_ENCODED_LEN);
        let raw = self
            .capture
            .as_ref()
            .expect("staged microphone capture")
            .pipes
            .audio();
        prefix.copy_from_slice(&header.encode());
        payload.copy_from_slice(&raw[..payload_bytes]);
        Ok(Some(length))
    }

    pub fn acknowledge(&mut self, header: PcmFrameHeader) -> bool {
        if self.staged != Some(header) {
            return false;
        }
        let length = header.payload_bytes() as usize;
        let Some(consumed) = self.consumed.checked_add(length as u64) else {
            self.retire(MicrophoneFailure::OutputOverflow);
            return false;
        };
        let capture = self.capture.as_mut().expect("staged microphone capture");
        if capture.maximum_audio_bytes.is_none() && capture.pipes.timed_out() {
            self.retire(MicrophoneFailure::Timeout);
            return false;
        }
        capture.pipes.consume_audio(length);
        if capture.maximum_audio_bytes.is_none() {
            capture.pipes.renew_progress_deadline();
        }
        self.consumed = consumed;
        self.staged = None;
        true
    }

    fn retire(&mut self, error: MicrophoneFailure) {
        self.staged = None;
        let _ = self.stop_and_reap();
        self.failure = Some(error);
    }
}
