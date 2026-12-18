//! Bounded utterance windows for clip-only recognizers.
//!
//! Uses the pinned Tongues Energy VAD threshold and conversational timings.
//! The clip limit includes pre-roll, so every emitted window fits PcmClip.

use crate::{EndpointPcmFramer, EndpointPcmRefusal, ENDPOINT_FRAME_BYTES, ENDPOINT_FRAME_SAMPLES};

// Quiet leading sounds can precede the first sustained threshold crossing.
const PRE_ROLL: usize = 40;
const START: usize = 3;
const MINIMUM_SPEECH: usize = 25;
const END_SILENCE: usize = 80;
const MAXIMUM_FRAMES: usize =
    conduit_audio::MAXIMUM_PCM_CLIP_FRAMES as usize / ENDPOINT_FRAME_SAMPLES;
const ENERGY_THRESHOLD: f32 = 0.02;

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
        Some(Self {
            framer: EndpointPcmFramer::default(),
            window: Window {
                pcm: vec![0; Self::backing_bytes()].into_boxed_slice(),
                frames: 0,
                onset: 0,
                speech: 0,
                silence: 0,
                trailing_frames: frames,
            },
        })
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
    onset: usize,
    speech: usize,
    silence: usize,
    trailing_frames: usize,
}

impl Window {
    fn push(
        &mut self,
        start: u64,
        frame: &[u8; ENDPOINT_FRAME_BYTES],
        consume: &mut impl FnMut(u64, &[u8], EnergyEndpointReason),
    ) {
        let speech = is_speech(frame);
        let offset = self.frames * ENDPOINT_FRAME_BYTES;
        self.pcm[offset..offset + ENDPOINT_FRAME_BYTES].copy_from_slice(frame);
        self.frames += 1;
        if self.speech == 0 {
            if speech {
                self.onset += 1;
                if self.onset == START {
                    self.speech = START;
                }
            } else {
                self.onset = 0;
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
        let reason = if self.silence == self.trailing_frames {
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

fn is_speech(frame: &[u8; ENDPOINT_FRAME_BYTES]) -> bool {
    let sum: f32 = frame
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let sample = f32::from(i16::from_le_bytes(*pair)) / 32768.0;
            sample * sample
        })
        .sum();
    (sum / ENDPOINT_FRAME_SAMPLES as f32).sqrt() >= ENERGY_THRESHOLD
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};

    #[test]
    fn queued_window_holds_exact_bytes_and_does_not_consume_a_pressured_carrier() {
        let mut endpoint = QueuedEnergyEndpoint::new(40).unwrap();
        for frame in 0..65 {
            let samples = [if frame < 25 { 16 } else { 0 }; ENDPOINT_FRAME_BYTES];
            assert_eq!(
                endpoint.push(&pcm(7, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &samples)),
                Ok(EndpointAdmission::Accepted)
            );
        }
        let pending = endpoint.pending().unwrap();
        assert_eq!((pending.clock, pending.start_frame), (7, 0));
        let expected = pending.pcm.to_vec();
        let mut clip_bytes = vec![0; conduit_audio::MAXIMUM_PCM_CLIP_BYTES];
        assert_eq!(
            pending.encode_clip_into(&mut clip_bytes[..1]),
            Err(conduit_audio::PcmClipError::BoundExceeded)
        );
        let extent = pending.encode_clip_into(&mut clip_bytes).unwrap();
        let clip = conduit_audio::PcmClipView::decode(&clip_bytes[..extent]).unwrap();
        assert_eq!(clip.frame_count() as usize * 2, expected.len());
        let first = clip.frames().next().unwrap().header;
        assert_eq!((first.clock_id(), first.start_frame()), (7, 0));
        assert!(clip
            .frames()
            .flat_map(|frame| frame.payload)
            .copied()
            .eq(expected.iter().copied()));
        let next = pcm(
            7,
            (65 * ENDPOINT_FRAME_SAMPLES) as u64,
            &[16; ENDPOINT_FRAME_BYTES],
        );
        assert_eq!(endpoint.push(&next), Ok(EndpointAdmission::Full));
        assert!(!endpoint.acknowledge(8, 0));
        assert_eq!(endpoint.pending().unwrap().pcm, expected);
        assert!(endpoint.acknowledge(7, 0));
        assert_eq!(endpoint.push(&next), Ok(EndpointAdmission::Accepted));
        endpoint.reset();
        assert!(endpoint.pending().is_none());
    }

    #[test]
    fn selected_silence_bound_keeps_a_short_pause_and_closes_at_four_hundred_ms() {
        let mut endpoint = EnergyEndpoint::with_trailing_frames(40).unwrap();
        let mut windows = Vec::new();
        for frame in 0..110 {
            let speech = (0..25).contains(&frame) || (45..70).contains(&frame);
            let samples = [if speech { 16 } else { 0 }; ENDPOINT_FRAME_BYTES];
            endpoint
                .push(
                    &pcm(1, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &samples),
                    |start, bytes, reason| {
                        windows.push((frame, start, bytes.len(), reason));
                    },
                )
                .unwrap();
        }
        assert_eq!(
            windows,
            [(
                109,
                0,
                110 * ENDPOINT_FRAME_BYTES,
                EnergyEndpointReason::Silence
            )]
        );
        assert!(EnergyEndpoint::with_trailing_frames(0).is_none());
    }

    #[test]
    fn longer_pause_splits_at_short_bound_but_remains_one_turn_at_six_hundred_ms() {
        for (trailing, expected) in [(40, &[104, 224][..]), (60, &[244][..])] {
            let mut endpoint = EnergyEndpoint::with_trailing_frames(trailing).unwrap();
            let mut closes = Vec::new();
            for frame in 0..245 {
                let speech = frame < 65 || (120..185).contains(&frame);
                let samples = [if speech { 16 } else { 0 }; ENDPOINT_FRAME_BYTES];
                endpoint
                    .push(
                        &pcm(1, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &samples),
                        |_, _, _| closes.push(frame),
                    )
                    .unwrap();
            }
            assert_eq!(closes, expected);
        }
    }

    #[test]
    fn sustained_speech_splits_at_the_clip_limit_and_reset_discards_partial_turn() {
        let mut endpoint = EnergyEndpoint::default();
        let mut captured = 0;
        let frame = [16; ENDPOINT_FRAME_BYTES];
        for index in 0..(MAXIMUM_FRAMES * 2 + MINIMUM_SPEECH) {
            let start = (index * ENDPOINT_FRAME_SAMPLES) as u64;
            let carrier = pcm(1, start, &frame);
            endpoint
                .push(&carrier, |first, pcm, reason| {
                    assert_eq!(
                        first,
                        (captured * MAXIMUM_FRAMES * ENDPOINT_FRAME_SAMPLES) as u64
                    );
                    assert_eq!(pcm.len(), MAXIMUM_FRAMES * ENDPOINT_FRAME_BYTES);
                    assert_eq!(reason, EnergyEndpointReason::MaximumDuration);
                    captured += 1;
                })
                .unwrap();
        }
        assert_eq!(captured, 2);
        endpoint.reset();
        for index in 0..END_SILENCE {
            let start = (index * ENDPOINT_FRAME_SAMPLES) as u64;
            let carrier = pcm(2, start, &[0; ENDPOINT_FRAME_BYTES]);
            endpoint
                .push(&carrier, |_, _, _| panic!("discarded speech was committed"))
                .unwrap();
        }
    }

    #[test]
    fn quiet_input_between_two_turns_keeps_both_capture_positions() {
        let mut endpoint = EnergyEndpoint::default();
        let initial_quiet = PRE_ROLL * 2;
        let interturn_quiet = END_SILENCE + PRE_ROLL;
        let second_onset = initial_quiet + MINIMUM_SPEECH + interturn_quiet;
        let speech_ranges = [
            initial_quiet..initial_quiet + MINIMUM_SPEECH,
            second_onset..second_onset + MINIMUM_SPEECH,
        ];
        let mut windows = Vec::new();
        for frame in 0..second_onset + MINIMUM_SPEECH + END_SILENCE {
            let active = speech_ranges.iter().any(|range| range.contains(&frame));
            let payload = [if active { 16 } else { 0 }; ENDPOINT_FRAME_BYTES];
            let carrier = pcm(5, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &payload);
            endpoint
                .push(&carrier, |start, samples, reason| {
                    assert_eq!(reason, EnergyEndpointReason::Silence);
                    windows.push((start, samples.len()));
                })
                .unwrap();
        }
        let window_bytes = (PRE_ROLL + MINIMUM_SPEECH + END_SILENCE) * ENDPOINT_FRAME_BYTES;
        assert_eq!(
            windows,
            [
                (
                    ((initial_quiet - PRE_ROLL) * ENDPOINT_FRAME_SAMPLES) as u64,
                    window_bytes
                ),
                (
                    ((second_onset - PRE_ROLL) * ENDPOINT_FRAME_SAMPLES) as u64,
                    window_bytes
                ),
            ]
        );
    }

    #[test]
    fn endpoint_windows_survive_uneven_carriers_across_turn_boundaries() {
        let starts = [20, 113];
        let frames = 190 * ENDPOINT_FRAME_SAMPLES;
        let samples = (0..frames)
            .flat_map(|sample| {
                let frame = sample / ENDPOINT_FRAME_SAMPLES;
                let active = starts
                    .iter()
                    .any(|start| (*start..*start + 30).contains(&frame));
                let value = if active {
                    4100 + (sample % 521) as i16
                } else {
                    0
                };
                value.to_le_bytes()
            })
            .collect::<Vec<_>>();

        let windows = |carrier_frames: usize| {
            let mut endpoint = QueuedEnergyEndpoint::new(40).unwrap();
            let mut output = Vec::new();
            for (index, payload) in samples.chunks(carrier_frames * 2).enumerate() {
                let input = pcm(7, (index * carrier_frames) as u64, payload);
                assert_eq!(endpoint.push(&input), Ok(EndpointAdmission::Accepted));
                if let Some(clip) = endpoint.pending() {
                    let (clock, start) = (clip.clock, clip.start_frame);
                    output.push((clock, start, clip.reason, clip.pcm.to_vec()));
                    assert!(endpoint.acknowledge(clock, start));
                }
            }
            output
        };

        let aligned = windows(ENDPOINT_FRAME_SAMPLES);
        assert_eq!(aligned.len(), 2);
        assert_eq!(windows(2047), aligned);
        assert_eq!(windows(333), aligned);
    }

    #[test]
    fn quiet_leading_sound_survives_late_threshold_crossing() {
        let mut endpoint = EnergyEndpoint::default();
        let backing_capacity = endpoint.allocation_capacity();
        let onset = 60;
        let quiet_attack = onset - 30;
        let frame = [1; ENDPOINT_FRAME_BYTES];
        let mut emitted = 0;
        for index in 0..onset + MINIMUM_SPEECH + END_SILENCE {
            let samples = if index == quiet_attack {
                frame
            } else if (onset..onset + MINIMUM_SPEECH).contains(&index) {
                [16; ENDPOINT_FRAME_BYTES]
            } else {
                [0; ENDPOINT_FRAME_BYTES]
            };
            let carrier = pcm(9, (index * ENDPOINT_FRAME_SAMPLES) as u64, &samples);
            endpoint
                .push(&carrier, |first, samples, reason| {
                    assert_eq!(reason, EnergyEndpointReason::Silence);
                    let first = first as usize / ENDPOINT_FRAME_SAMPLES;
                    assert!(first <= quiet_attack, "quiet attack was discarded");
                    let offset = (quiet_attack - first) * ENDPOINT_FRAME_BYTES;
                    assert_eq!(&samples[offset..offset + ENDPOINT_FRAME_BYTES], &frame);
                    emitted += 1;
                })
                .unwrap();
        }
        assert_eq!(emitted, 1);
        assert_eq!(endpoint.allocation_capacity(), backing_capacity);
    }

    fn pcm(clock: u64, start: u64, frame: &[u8]) -> Vec<u8> {
        PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            16_000,
            PcmChannelLayout::Mono,
            u16::try_from(frame.len() / 2).unwrap(),
            clock,
            start,
            false,
        )
        .unwrap()
        .encode_frame(frame)
        .unwrap()
    }
}
