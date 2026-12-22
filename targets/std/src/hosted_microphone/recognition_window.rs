//! Finite, clip-relative 16 kHz signed mono to 22.05 kHz float projection.
//! The caller selects the span. This mechanism makes no speech, retention,
//! consent or speaker decision and keeps no samples between requests.
use super::RecognitionInterval;
use conduit_audio::PcmClipView;

const PHASES: usize = 441;
const STEP: usize = 320;
const TAPS: usize = 32;
const LEFT: usize = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowRefusal {
    InvalidExtent,
    InsufficientContext,
    DifferentClip,
    Storage,
}

/// Offsets refer to the target grid whose zero is the first source frame.
/// Equality includes the full source interval, even for overlapping windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecognitionWindow {
    source: RecognitionInterval,
    offset: u32,
    frames: u32,
}
impl RecognitionWindow {
    pub const PROFILE: &'static str = "audio/s16-mono-16000-to-f32-22050-hann-sinc32@1";
    pub fn source(self) -> RecognitionInterval {
        self.source
    }
    pub fn offset(self) -> u32 {
        self.offset
    }
    pub fn frames(self) -> u32 {
        self.frames
    }
}

/// Centered, DC-normalized Hann-windowed sinc. A complete source halo is
/// mandatory. No padding, hidden shift, phase reset at block boundaries or
/// borrowing samples from another utterance.
pub struct PreparedRecognitionWindow {
    phases: Vec<[f64; TAPS]>,
}
impl PreparedRecognitionWindow {
    pub fn prepare() -> Result<Self, WindowRefusal> {
        use std::f64::consts::PI;
        let mut phases = Vec::new();
        phases
            .try_reserve_exact(PHASES)
            .map_err(|_| WindowRefusal::Storage)?;
        for phase in 0..PHASES {
            let mut taps: [f64; TAPS] = std::array::from_fn(|i| {
                let x = PI * (i as f64 - LEFT as f64 - phase as f64 / PHASES as f64);
                if x == 0.0 {
                    1.0
                } else {
                    x.sin() / x * (0.5 + 0.5 * (x / 16.0).cos())
                }
            });
            let scale = 32768.0 * taps.iter().sum::<f64>();
            for tap in &mut taps {
                *tap /= scale;
            }
            phases.push(taps);
        }
        Ok(Self { phases })
    }

    pub fn project(
        &self,
        source: RecognitionInterval,
        encoded: &[u8],
        offset: u32,
        output: &mut [u8],
    ) -> Result<RecognitionWindow, WindowRefusal> {
        let (dest, tail) = output.as_chunks_mut::<4>();
        if dest.is_empty() || !tail.is_empty() || dest.len() > 6 * 22_050 || offset > 6 * 22_050 {
            return Err(WindowRefusal::InvalidExtent);
        }
        if !source.matches_clip(encoded) {
            return Err(WindowRefusal::DifferentClip);
        }
        let clip = PcmClipView::decode(encoded).map_err(|_| WindowRefusal::DifferentClip)?;
        let first = offset as usize * STEP;
        let last = first + (dest.len() - 1) * STEP;
        let start = (first / PHASES)
            .checked_sub(LEFT)
            .ok_or(WindowRefusal::InsufficientContext)?;
        if last / PHASES + TAPS - LEFT > clip.frame_count() as usize {
            return Err(WindowRefusal::InsufficientContext);
        }
        // The opaque interval was minted only for fully validated mono S16.
        let mut samples = clip
            .frames()
            .flat_map(|block| {
                block
                    .payload
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|v| i16::from_le_bytes(*v))
            })
            .skip(start);
        let mut history = [0i16; TAPS];
        let mut end = start;
        for (index, bytes) in dest.iter_mut().enumerate() {
            let position = first + index * STEP;
            let needed = position / PHASES + TAPS - LEFT;
            while end < needed {
                history[end % TAPS] = samples.next().expect("validated source extent");
                end += 1;
            }
            let value = self.phases[position % PHASES]
                .iter()
                .enumerate()
                .map(|(i, tap)| *tap * f64::from(history[(end + i) % TAPS]))
                .sum::<f64>();
            *bytes = (value as f32).to_le_bytes();
        }
        Ok(RecognitionWindow {
            source,
            offset,
            frames: dest.len() as u32,
        })
    }
}
