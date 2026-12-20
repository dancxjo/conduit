//! One bounded pull stream from a selected standing ALSA capture.
use super::*;
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use conduit_std_offers::MICROPHONE_PCM_BLOCK_FRAMES;

const BLOCK_BYTES: usize = MICROPHONE_PCM_BLOCK_FRAMES as usize * BYTES_PER_SAMPLE as usize;
// Only poll for fresh audio while fewer than one complete block is buffered.
const AUDIO_CAPACITY: usize = BLOCK_BYTES + 4096;

// The AArch64 Pi target has a 64 MiB checked heap arena. The single ALSA
// capture process must leave room for the admitted kernel and stream.
#[cfg(target_arch = "aarch64")]
const PROVIDER_ADDRESS_SPACE: usize = 32 * 1024 * 1024;
#[cfg(not(target_arch = "aarch64"))]
const PROVIDER_ADDRESS_SPACE: usize = 128 * 1024 * 1024;
const PROVIDER_LAUNCH_BACKING: usize = 64 * 1024;

#[cfg(target_os = "linux")]
pub(super) fn limit_provider(command: &mut Command) -> Result<(), MicrophoneFailure> {
    use std::os::unix::process::CommandExt;
    command.env_clear().env("LC_ALL", "C");
    // SAFETY: the child only invokes async-signal-safe syscalls before exec.
    unsafe {
        command.pre_exec(|| {
            let bytes = PROVIDER_ADDRESS_SPACE as libc::rlim_t;
            let address_space = libc::rlimit {
                rlim_cur: bytes,
                rlim_max: bytes,
            };
            let core = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            if libc::setrlimit(libc::RLIMIT_AS, &address_space) != 0
                || libc::setrlimit(libc::RLIMIT_CORE, &core) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub(super) fn limit_provider(_: &mut Command) -> Result<(), MicrophoneFailure> {
    Err(MicrophoneFailure::InvalidProvider)
}

pub(crate) struct PreparedStandingPcm {
    buffers: provider_io::CaptureBuffers,
    clock: u64,
}

pub(crate) struct StandingMicrophonePcm {
    pipes: provider_io::CapturePipes,
    clock: u64,
    next_frame: u64,
    staged: Option<PcmFrameHeader>,
}

impl AlsaMicrophoneAdapter {
    pub(crate) const fn standing_pcm_buffer_bytes() -> usize {
        AUDIO_CAPACITY + MAXIMUM_DIAGNOSTIC_BYTES + PROVIDER_ADDRESS_SPACE + PROVIDER_LAUNCH_BACKING
    }

    pub(crate) fn prepare_standing_pcm(
        &self,
        clock: u64,
    ) -> Result<PreparedStandingPcm, MicrophoneFailure> {
        if clock == 0 || self.format != AlsaMicrophoneFormat::AlsaPlug {
            return Err(MicrophoneFailure::InvalidLimits);
        }
        let buffers =
            provider_io::CaptureBuffers::prepare(AUDIO_CAPACITY, MAXIMUM_DIAGNOSTIC_BYTES)?;
        // Keep the block-sized user-space queue. Reserve a separate bounded
        // Linux pipe window from the selected capture profile before launch.
        buffers.reserve_standing_output(raw_bytes_for_duration(self.limits.capture_milliseconds));
        Ok(PreparedStandingPcm { buffers, clock })
    }

    // Preparation and launch belong to the same exclusively reserved adapter.
    pub(crate) fn begin_standing_pcm(
        &mut self,
        prepared: PreparedStandingPcm,
        cancelled: impl FnMut() -> bool,
    ) -> Result<StandingMicrophonePcm, MicrophoneFailure> {
        Ok(StandingMicrophonePcm {
            pipes: self.begin_capture_pipes(prepared.buffers, true, cancelled)?,
            clock: prepared.clock,
            next_frame: 0,
            staged: None,
        })
    }
}

impl StandingMicrophonePcm {
    pub(crate) fn poll(
        &mut self,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<MicrophonePcmPoll, MicrophoneFailure> {
        if cancelled() {
            return Err(MicrophoneFailure::Cancelled);
        }
        if self.pipes.progress_expired() {
            return Err(MicrophoneFailure::Timeout);
        }
        if let Some(header) = self.staged {
            return Ok(MicrophonePcmPoll::Ready(header));
        }
        if self.pipes.audio().len() < BLOCK_BYTES {
            let status = self.pipes.poll(&mut cancelled)?;
            if self
                .pipes
                .diagnostics()
                .windows(b"rate is not accurate".len())
                .any(|line| line == b"rate is not accurate")
            {
                return Err(MicrophoneFailure::InexactFormat);
            }
            if status.is_some() {
                return Err(MicrophoneFailure::ProviderLost);
            }
        }
        if self.pipes.audio().len() < BLOCK_BYTES {
            return Ok(MicrophonePcmPoll::Waiting);
        }
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            SAMPLE_RATE_HZ,
            PcmChannelLayout::Mono,
            MICROPHONE_PCM_BLOCK_FRAMES,
            self.clock,
            self.next_frame,
            false,
        )
        .map_err(|_| MicrophoneFailure::OutputOverflow)?;
        self.staged = Some(header);
        Ok(MicrophonePcmPoll::Ready(header))
    }

    pub(crate) fn retire(&mut self) -> Result<(), MicrophoneFailure> {
        self.pipes.retire()
    }

    pub(crate) fn pending(&self) -> Option<(PcmFrameHeader, &[u8])> {
        Some((self.staged?, &self.pipes.audio()[..BLOCK_BYTES]))
    }

    pub(crate) fn acknowledge(&mut self, header: PcmFrameHeader) -> bool {
        if self.staged != Some(header) {
            return false;
        }
        let Some(next) = self
            .next_frame
            .checked_add(u64::from(MICROPHONE_PCM_BLOCK_FRAMES))
        else {
            return false;
        };
        self.pipes.acknowledge_audio(BLOCK_BYTES);
        self.next_frame = next;
        self.staged = None;
        true
    }
}
