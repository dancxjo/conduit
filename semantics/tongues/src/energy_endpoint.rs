//! Bounded utterance windows for clip-only recognizers.
//!
//! Defaults to the Tongues Energy VAD threshold and conversational timings.
//! The clip limit includes pre-roll, so every emitted window fits PcmClip.

use crate::{EndpointPcmFramer, EndpointPcmRefusal, ENDPOINT_FRAME_BYTES, ENDPOINT_FRAME_SAMPLES};

// Quiet leading sounds can precede the first sustained threshold crossing.
const PRE_ROLL: usize = 40;
const START: usize = 3;
const MINIMUM_SPEECH: usize = 25;
const END_SILENCE: usize = crate::DEFAULT_TRAILING_SILENCE_FRAMES as usize;
const MAXIMUM_FRAMES: usize =
    conduit_audio::MAXIMUM_PCM_CLIP_FRAMES as usize / ENDPOINT_FRAME_SAMPLES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnergyEndpointReason {
    Silence,
    MaximumDuration,
}

/// Preparation allocates one window. Push only writes to admitted storage.
/// Cancellation and discontinuity handling can discard it without a commit.
pub struct EnergyEndpoint {
    framer: EndpointPcmFramer,
    window: Window,
}

impl Default for EnergyEndpoint {
    fn default() -> Self {
        Self::with_trailing_frames(END_SILENCE).expect("default endpoint window is valid")
    }
}

impl EnergyEndpoint {
    /// Select an exact trailing-silence window in 10 ms frames.
    pub fn with_trailing_frames(frames: usize) -> Option<Self> {
        if !(1..MAXIMUM_FRAMES).contains(&frames) {
            return None;
        }
        let mut settings = crate::EndpointSettings::from_configuration(&[])?;
        settings.trailing = frames;
        Some(Self::configured(settings))
    }

    fn configured(settings: crate::EndpointSettings) -> Self {
        Self {
            framer: EndpointPcmFramer::default(),
            window: Window {
                pcm: vec![0; Self::backing_bytes()].into_boxed_slice(),
                frames: 0,
                onset: 0,
                speech: 0,
                silence: 0,
                settings,
            },
        }
    }
    pub const fn backing_bytes() -> usize {
        MAXIMUM_FRAMES * ENDPOINT_FRAME_BYTES
    }

    pub fn allocation_capacity(&self) -> usize {
        self.window.pcm.len()
    }

    /// Calls the local consumer for complete utterances only. Starting sample
    /// positions are in the input clock. A refused carrier has no effects.
    pub fn push(
        &mut self,
        carrier: &[u8],
        mut consume: impl FnMut(u64, &[u8], EnergyEndpointReason),
    ) -> Result<(), EndpointPcmRefusal> {
        self.framer.push(carrier, |start, frame| {
            self.window.push(start, frame, &mut consume);
        })
    }

    /// Discard any open utterance and reset continuity for the next source.
    pub fn reset(&mut self) {
        self.framer.reset();
        self.window.clear();
    }
}

/// A prepared one-window output slot. The owner acknowledges the exact window
/// only after its downstream Cord has accepted it.
pub struct QueuedEnergyEndpoint {
    endpoint: EnergyEndpoint,
    output: Box<[u8]>,
    pending: Option<(u64, u64, usize, EnergyEndpointReason)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointAdmission {
    Accepted,
    Full,
}

pub struct PendingUtterance<'a> {
    pub clock: u64,
    pub start_frame: u64,
    pub pcm: &'a [u8],
    pub reason: EnergyEndpointReason,
}

impl PendingUtterance<'_> {
    /// Encode the exact capture coordinates and samples into caller-owned
    /// Cord staging. An undersized buffer leaves the pending window intact.
    pub fn encode_clip_into(
        &self,
        output: &mut [u8],
    ) -> Result<usize, conduit_audio::PcmClipError> {
        use conduit_audio::{
            PcmChannelLayout, PcmClipError, PcmFrameHeader, PcmSampleRepresentation,
        };
        let profile = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            crate::ENDPOINT_SAMPLE_RATE_HZ,
            PcmChannelLayout::Mono,
            1,
            self.clock,
            self.start_frame,
            false,
        )
        .map_err(|_| PcmClipError::MalformedFrame)?;
        conduit_audio::encode_contiguous_pcm_clip_into(profile, self.pcm, output)
    }
}

// Even with a partially filled detector frame, a carrier cannot hold enough
// new speech for a second utterance after the first emits.
const _: () = assert!(
    conduit_audio::MAXIMUM_PCM_FRAMES_PER_BLOCK as usize / ENDPOINT_FRAME_SAMPLES + 1
        < MINIMUM_SPEECH
);

impl QueuedEnergyEndpoint {
    pub fn new(trailing_frames: usize) -> Option<Self> {
        Some(Self {
            endpoint: EnergyEndpoint::with_trailing_frames(trailing_frames)?,
            output: vec![0; EnergyEndpoint::backing_bytes()].into_boxed_slice(),
            pending: None,
        })
    }

    pub fn configured(settings: crate::EndpointSettings) -> Self {
        Self {
            endpoint: EnergyEndpoint::configured(settings),
            output: vec![0; EnergyEndpoint::backing_bytes()].into_boxed_slice(),
            pending: None,
        }
    }

    pub const fn backing_bytes() -> usize {
        2 * EnergyEndpoint::backing_bytes()
    }

    pub fn push(&mut self, carrier: &[u8]) -> Result<EndpointAdmission, EndpointPcmRefusal> {
        if self.pending.is_some() {
            return Ok(EndpointAdmission::Full);
        }
        let (header, _) = conduit_audio::PcmFrameHeader::decode_frame(carrier)
            .map_err(|_| EndpointPcmRefusal::MalformedCarrier)?;
        self.endpoint.push(carrier, |start, bytes, reason| {
            self.output[..bytes.len()].copy_from_slice(bytes);
            self.pending = Some((header.clock_id(), start, bytes.len(), reason));
        })?;
        Ok(EndpointAdmission::Accepted)
    }

    pub fn pending(&self) -> Option<PendingUtterance<'_>> {
        let (clock, start_frame, len, reason) = self.pending?;
        Some(PendingUtterance {
            clock,
            start_frame,
            pcm: &self.output[..len],
            reason,
        })
    }

    pub fn acknowledge(&mut self, clock: u64, start_frame: u64) -> bool {
        if !self
            .pending
            .is_some_and(|(active_clock, start, ..)| active_clock == clock && start == start_frame)
        {
            return false;
        }
        self.pending = None;
        true
    }

    pub fn reset(&mut self) {
        self.endpoint.reset();
        self.pending = None;
    }
}

struct Window {
    pcm: Box<[u8]>,
    frames: usize,
    onset: u32,
    speech: usize,
    silence: usize,
    settings: crate::EndpointSettings,
}

impl Window {
    fn push(
        &mut self,
        start: u64,
        frame: &[u8; ENDPOINT_FRAME_BYTES],
        consume: &mut impl FnMut(u64, &[u8], EnergyEndpointReason),
    ) {
        let speech = is_speech(frame, self.settings.minimum_rms);
        let offset = self.frames * ENDPOINT_FRAME_BYTES;
        self.pcm[offset..offset + ENDPOINT_FRAME_BYTES].copy_from_slice(frame);
        self.frames += 1;
        if self.speech == 0 {
            // Three qualifying frames within the selected finite window.
            // With the default width all three must be consecutive.
            self.onset = ((self.onset << 1) | u32::from(speech)) & self.settings.onset_mask;
            if self.onset.count_ones() as usize == START {
                self.speech = START;
            } else if !speech {
                self.retain_tail(PRE_ROLL);
            }
            return;
        }

        if speech {
            self.speech += 1;
            self.silence = 0;
        } else {
            self.silence += 1;
        }
        let reason = if self.silence == self.settings.trailing {
            EnergyEndpointReason::Silence
        } else if self.frames == MAXIMUM_FRAMES {
            EnergyEndpointReason::MaximumDuration
        } else {
            return;
        };
        if self.speech >= MINIMUM_SPEECH {
            let first = start - ((self.frames - 1) * ENDPOINT_FRAME_SAMPLES) as u64;
            consume(
                first,
                &self.pcm[..self.frames * ENDPOINT_FRAME_BYTES],
                reason,
            );
        }
        let tail = match reason {
            EnergyEndpointReason::Silence => PRE_ROLL,
            EnergyEndpointReason::MaximumDuration => 0,
        };
        self.retain_tail(tail);
        self.onset = 0;
        self.speech = 0;
        self.silence = 0;
    }

    fn retain_tail(&mut self, frames: usize) {
        let retained = self.frames.min(frames);
        self.pcm.copy_within(
            (self.frames - retained) * ENDPOINT_FRAME_BYTES..self.frames * ENDPOINT_FRAME_BYTES,
            0,
        );
        self.frames = retained;
    }

    fn clear(&mut self) {
        self.frames = 0;
        self.onset = 0;
        self.speech = 0;
        self.silence = 0;
    }
}

fn is_speech(frame: &[u8; ENDPOINT_FRAME_BYTES], threshold: f32) -> bool {
    let sum: f32 = frame
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let sample = f32::from(i16::from_le_bytes(*pair)) / 32768.0;
            sample * sample
        })
        .sum();
    (sum / ENDPOINT_FRAME_SAMPLES as f32).sqrt() >= threshold
}

#[cfg(test)]
#[path = "energy_endpoint_tests.rs"]
mod tests;
