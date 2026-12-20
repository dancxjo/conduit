//! Fenced test of aligned PCM projection with independent capture custody.

mod acoustic_custody;
mod alignment;
mod capture_projection;
mod proc_position;
mod write_custody;

const TAPS: usize = 192;
const MAX_BLOCK: usize = 160;
const Q15: i64 = 1 << 15;

struct PlaybackReference {
    coefficients: [i16; TAPS],
    history: [i16; 2 * TAPS],
    next_slot: usize,
    next_frame: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    ExtentMismatch,
    ExtentTooLarge,
    FrameOverflow,
    Discontinuous { expected: u64, actual: u64 },
}

impl PlaybackReference {
    fn new(coefficients: [i16; TAPS]) -> Self {
        Self {
            coefficients,
            history: [0; 2 * TAPS],
            next_slot: 0,
            next_frame: None,
        }
    }

    fn reset(&mut self) {
        self.history.fill(0);
        self.next_slot = 0;
        self.next_frame = None;
    }

    // Coordinates are in a common, previously established frame basis.
    // Refusals leave the caller's output and the retained history unchanged.
    fn project(
        &mut self,
        first_frame: u64,
        render: &[i16],
        capture: &[i16],
        residual: &mut [i16],
    ) -> Result<(), Refusal> {
        if render.is_empty() || render.len() != capture.len() || capture.len() != residual.len() {
            return Err(Refusal::ExtentMismatch);
        }
        if render.len() > MAX_BLOCK {
            return Err(Refusal::ExtentTooLarge);
        }
        let extent = render.len() as u64;
        let end = first_frame
            .checked_add(extent)
            .ok_or(Refusal::FrameOverflow)?;
        if let Some(expected) = self.next_frame
            && first_frame != expected
        {
            return Err(Refusal::Discontinuous {
                expected,
                actual: first_frame,
            });
        }
        for ((&played, &observed), residual) in render.iter().zip(capture).zip(residual) {
            self.history[self.next_slot] = played;
            self.history[self.next_slot + TAPS] = played;
            let history = &self.history[self.next_slot + 1..=self.next_slot + TAPS];
            let predicted = history
                .iter()
                .zip(&self.coefficients)
                .map(|(&sample, &coefficient)| i64::from(sample) * i64::from(coefficient))
                .sum::<i64>()
                / Q15;
            *residual =
                (i64::from(observed) - predicted).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            self.next_slot = (self.next_slot + 1) % TAPS;
        }
        self.next_frame = Some(end);
        Ok(())
    }
}

#[test]
fn independent_observation_survives_projection_across_ring_wrap() {
    let mut coefficients = [0; TAPS];
    coefficients[TAPS - 3] = 16384;
    coefficients[TAPS - 9] = 8192;
    let mut reference = PlaybackReference::new(coefficients);
    let render: [i16; 480] = core::array::from_fn(|i| ((44 * i) % 32768) as i16 - 16384);
    let capture: [i16; 480] = core::array::from_fn(|i| {
        let delayed = |delay| i.checked_sub(delay).map_or(0, |j| render[j]);
        delayed(2) / 2 + delayed(8) / 4 + 17
    });
    let original = capture;
    let mut residual = [0; 480];
    for offset in [0, 160, 320] {
        let block = offset..offset + 160;
        reference
            .project(
                52 + offset as u64,
                &render[block.clone()],
                &capture[block.clone()],
                &mut residual[block],
            )
            .unwrap();
    }
    assert_eq!(capture, original);
    assert_eq!(residual, [17; 480]);
}

#[test]
fn gaps_refuse_without_overwriting_output_or_advancing_history() {
    let mut coefficients = [0; TAPS];
    coefficients[TAPS - 2] = 16384;
    let mut reference = PlaybackReference::new(coefficients);
    let mut residual = [99];
    reference.project(10, &[200], &[0], &mut residual).unwrap();
    assert_eq!(residual, [0]);
    residual = [99];
    assert_eq!(
        reference.project(12, &[0], &[0], &mut residual),
        Err(Refusal::Discontinuous {
            expected: 11,
            actual: 12
        })
    );
    assert_eq!(residual, [99]);
    reference.project(11, &[0], &[117], &mut residual).unwrap();
    assert_eq!(residual, [17]);
    reference.reset();
    reference.project(30, &[0], &[17], &mut residual).unwrap();
    assert_eq!(residual, [17]);
}

#[test]
fn extent_and_frame_overflow_refuse_before_mutation() {
    let mut reference = PlaybackReference::new([0; TAPS]);
    let mut residual = [99];
    assert_eq!(
        reference.project(0, &[0], &[], &mut residual),
        Err(Refusal::ExtentMismatch)
    );
    assert_eq!(
        reference.project(u64::MAX, &[0], &[0], &mut residual),
        Err(Refusal::FrameOverflow)
    );
    assert_eq!(residual, [99]);
    reference.project(100, &[0], &[17], &mut residual).unwrap();
    assert_eq!(residual, [17]);
}

#[test]
fn prediction_accumulates_in_wide_storage_and_saturates_only_the_residual() {
    let mut reference = PlaybackReference::new([i16::MAX; TAPS]);
    let mut residual = [0; MAX_BLOCK];
    for first in [0, MAX_BLOCK as u64] {
        reference
            .project(
                first,
                &[i16::MAX; MAX_BLOCK],
                &[i16::MIN; MAX_BLOCK],
                &mut residual,
            )
            .unwrap();
        assert_eq!(residual, [i16::MIN; MAX_BLOCK]);
    }
}

#[test]
fn oversized_block_refuses_without_writing() {
    let mut reference = PlaybackReference::new([0; TAPS]);
    let mut residual = [99; MAX_BLOCK + 1];
    assert_eq!(
        reference.project(0, &[0; MAX_BLOCK + 1], &[0; MAX_BLOCK + 1], &mut residual),
        Err(Refusal::ExtentTooLarge)
    );
    assert_eq!(residual, [99; MAX_BLOCK + 1]);
}
