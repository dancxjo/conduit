//! Signal evidence for one contiguous capture used in recognition.

use super::{
    PlaybackProjectionOutcome, RecognitionProjectionOutcome, MAXIMUM_RECOGNITION_PROJECTION_FRAMES,
};
use conduit_audio::{PcmChannelLayout, PcmClipView, PcmSampleRepresentation};
use conduit_tongues::SpeechRecognitionResult;
use sha2::{Digest, Sha256};

// The finite recognition provider admits at most six seconds of 16 kHz PCM.
const MAXIMUM_CAPTURE_FRAMES: u64 = conduit_audio::MAXIMUM_PCM_CLIP_FRAMES as u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackEchoEvidenceRefusal {
    WrongStream,
    DiscontinuousCapture,
    ExtentExceeded,
    InvalidRecognitionClip,
    WrongRecognitionWindow,
    RecognitionPcmMismatch,
    RecognitionResultMismatch,
}

/// Energy over the same raw and derived frames. It is evidence of how much
/// of the capture the aligned speaker reference explains, without claiming
/// who spoke, what was said, or whether a user turn should be committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackEchoSummary {
    pub capture_stream: u64,
    pub playback_stream: u64,
    pub first_capture_frame: u64,
    pub capture_frames: u64,
    /// Capture frames for which the caller supplied a playback reference,
    /// including references refused during alignment or projection.
    pub playback_reference_frames: u64,
    pub projected_frames: u64,
    pub raw_energy: u64,
    pub projected_raw_energy: u64,
    pub residual_energy: u64,
}

pub struct PlaybackEchoEvidence {
    summary: PlaybackEchoSummary,
    derived_digest: Sha256,
}

/// Evidence tied to one exact, validated recognition input. The private
/// fields keep arbitrary signal summaries from standing in for a bound clip.
#[derive(Debug)]
pub struct BoundPlaybackEcho {
    summary: PlaybackEchoSummary,
    clip_sha256: [u8; 32],
    clip_bytes: u32,
}

/// Local correlation within one capture session. This is neither a durable
/// speaker identifier nor evidence that a speaker is present. A cross-session
/// consumer must separately qualify the owning capture and Play.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RecognitionInterval {
    clock: u64,
    first: u64,
    frames: u64,
    clip_bytes: u32,
    clip_sha256: [u8; 32],
}

impl RecognitionInterval {
    pub(in crate::hosted_microphone) fn matches_clip(self, encoded: &[u8]) -> bool {
        encoded.len() == self.clip_bytes as usize
            && <[u8; 32]>::from(Sha256::digest(encoded)) == self.clip_sha256
    }
}

impl std::fmt::Debug for RecognitionInterval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecognitionInterval(..)")
    }
}

impl BoundPlaybackEcho {
    /// Evidence sealed with this exact clip, available before recognition.
    /// Zero reference frames alone do not establish that playback was idle.
    pub fn summary(&self) -> PlaybackEchoSummary {
        self.summary
    }

    /// Supply the same opaque key to parallel consumers before ASR completes.
    pub fn interval(&self) -> RecognitionInterval {
        RecognitionInterval {
            clock: self.summary.capture_stream,
            first: self.summary.first_capture_frame,
            frames: self.summary.capture_frames,
            clip_bytes: self.clip_bytes,
            clip_sha256: self.clip_sha256,
        }
    }

    /// Match the provider result while it still carries its input extent and
    /// digest, before projecting a terminal event into the Chat Flow.
    pub fn match_recognition_result(
        &self,
        result: &SpeechRecognitionResult,
    ) -> Result<PlaybackEchoSummary, PlaybackEchoEvidenceRefusal> {
        let (bytes, digest) = match result {
            SpeechRecognitionResult::Recognized(result) => {
                (*result.audio_extent_bytes(), result.audio_sha256().get())
            }
            SpeechRecognitionResult::NoSpeech(result) => {
                (*result.audio_extent_bytes(), result.audio_sha256().get())
            }
        };
        if bytes != self.clip_bytes || digest != &self.clip_sha256 {
            return Err(PlaybackEchoEvidenceRefusal::RecognitionResultMismatch);
        }
        Ok(self.summary)
    }
}

impl PlaybackEchoEvidence {
    pub fn new(
        playback_stream: u64,
        capture_stream: u64,
        first_capture_frame: u64,
    ) -> Result<Self, PlaybackEchoEvidenceRefusal> {
        if playback_stream == 0 || capture_stream == 0 || playback_stream == capture_stream {
            return Err(PlaybackEchoEvidenceRefusal::WrongStream);
        }
        Ok(Self {
            summary: PlaybackEchoSummary {
                playback_stream,
                capture_stream,
                first_capture_frame,
                capture_frames: 0,
                playback_reference_frames: 0,
                projected_frames: 0,
                raw_energy: 0,
                projected_raw_energy: 0,
                residual_energy: 0,
            },
            derived_digest: Sha256::new(),
        })
    }

    pub fn summary(&self) -> PlaybackEchoSummary {
        self.summary
    }

    /// Match decoded PCM bytes, capture stream and time extent against the
    /// exact derived samples that were measured. Clips may use different
    /// block boundaries, so the aggregate sample digest is checked first.
    pub fn bind_recognition_clip(
        &self,
        encoded: &[u8],
    ) -> Result<BoundPlaybackEcho, PlaybackEchoEvidenceRefusal> {
        use PlaybackEchoEvidenceRefusal as Refusal;
        let clip = PcmClipView::decode(encoded).map_err(|_| Refusal::InvalidRecognitionClip)?;
        let profile = clip.profile();
        let first = clip
            .frames()
            .next()
            .ok_or(Refusal::InvalidRecognitionClip)?;
        if *profile.representation() != PcmSampleRepresentation::Signed16LittleEndian
            || *profile.layout() != PcmChannelLayout::Mono
            || *profile.sample_rate_hz() != super::CAPTURE_RATE
            || *profile.clock_id() != self.summary.capture_stream
            || first.header.start_frame != self.summary.first_capture_frame
            || u64::from(clip.frame_count()) != self.summary.capture_frames
        {
            return Err(Refusal::WrongRecognitionWindow);
        }
        let mut digest = Sha256::new();
        for frame in clip.frames() {
            digest.update(frame.payload);
        }
        if digest.finalize() != self.derived_digest.clone().finalize() {
            return Err(Refusal::RecognitionPcmMismatch);
        }
        Ok(BoundPlaybackEcho {
            summary: self.summary,
            clip_sha256: Sha256::digest(encoded).into(),
            clip_bytes: encoded.len() as u32,
        })
    }

    pub(super) fn check_block(
        &self,
        playback_stream: u64,
        capture_stream: u64,
        first: u64,
        frames: usize,
    ) -> Result<(), PlaybackEchoEvidenceRefusal> {
        if self.summary.playback_stream != playback_stream
            || self.summary.capture_stream != capture_stream
        {
            return Err(PlaybackEchoEvidenceRefusal::WrongStream);
        }
        let expected = self
            .summary
            .first_capture_frame
            .checked_add(self.summary.capture_frames);
        if expected != Some(first) {
            return Err(PlaybackEchoEvidenceRefusal::DiscontinuousCapture);
        }
        if self.summary.capture_frames + frames as u64 > MAXIMUM_CAPTURE_FRAMES
            || first.checked_add(frames as u64).is_none()
        {
            return Err(PlaybackEchoEvidenceRefusal::ExtentExceeded);
        }
        Ok(())
    }

    pub(super) fn record(
        &mut self,
        raw: &[i16],
        derived: &[i16],
        has_playback_reference: bool,
        outcome: &PlaybackProjectionOutcome,
    ) {
        let energy = |samples: &[i16]| {
            samples
                .iter()
                .map(|&sample| i64::from(sample).pow(2) as u64)
                .sum::<u64>()
        };
        let raw_energy = energy(raw);
        self.summary.capture_frames += raw.len() as u64;
        self.summary.raw_energy += raw_energy;
        self.summary.residual_energy += energy(derived);
        let mut bytes = [0; 2 * MAXIMUM_RECOGNITION_PROJECTION_FRAMES];
        for (&sample, slot) in derived.iter().zip(bytes.as_chunks_mut::<2>().0) {
            slot.copy_from_slice(&sample.to_le_bytes());
        }
        self.derived_digest.update(&bytes[..2 * derived.len()]);
        if has_playback_reference {
            self.summary.playback_reference_frames += raw.len() as u64;
        }
        if matches!(
            outcome,
            PlaybackProjectionOutcome::Recognition(
                RecognitionProjectionOutcome::Projected
                    | RecognitionProjectionOutcome::PhaseCorrected { .. }
            )
        ) {
            self.summary.projected_frames += raw.len() as u64;
            self.summary.projected_raw_energy += raw_energy;
        }
    }
}

impl RecognitionInterval {
    pub(crate) fn ends_within(self, accepted_frames: u64) -> bool {
        self.frames != 0
            && self
                .first
                .checked_add(self.frames)
                .is_some_and(|end| end <= accepted_frames)
    }

    pub(in crate::hosted_microphone) fn capture_clock(self) -> u64 {
        self.clock
    }
}

#[test]
fn qualification_preserves_interval_and_refuses_a_replacement_producer() {
    use crate::hosted_microphone::FiniteCaptureSource;
    use conduit_core::bind_active_play;
    let source = |boot: &str| {
        let play = bind_active_play(&"plan".into(), &"host".into(), &boot.into(), 1);
        FiniteCaptureSource::bind(&play, &"capture".into()).unwrap()
    };
    let original = source("original");
    let next = source("next");
    let interval = RecognitionInterval {
        clock: original.clock(),
        first: 42,
        frames: 1600,
        clip_bytes: 3300,
        clip_sha256: [3; 32],
    };
    let bound = original.qualify(interval).unwrap();
    assert_eq!(next.qualify(interval), None);
    for other in [
        RecognitionInterval {
            first: 43,
            ..interval
        },
        RecognitionInterval {
            frames: 1599,
            ..interval
        },
        RecognitionInterval {
            clip_bytes: 3301,
            ..interval
        },
        RecognitionInterval {
            clip_sha256: [4; 32],
            ..interval
        },
    ] {
        assert_ne!(bound, original.qualify(other).unwrap());
    }
    let restarted = RecognitionInterval {
        clock: next.clock(),
        ..interval
    };
    assert_ne!(bound, next.qualify(restarted).unwrap());
    assert_eq!(format!("{bound:?}"), "QualifiedRecognitionInterval(..)");
}
