//! Fit the physical fixture on its calibration prefix only.

use super::{BLOCK, PLAYBACK_FILTER_TAPS};

const TRAINING_END: usize = 16 * BLOCK;
const CALIBRATION_END: usize = 22 * BLOCK;
const ADAPTATION_PASSES: usize = 12;

pub(super) fn excitation(frame: usize) -> i16 {
    if frame < BLOCK {
        return 0;
    }
    let noise = |index: usize| {
        let mut bits = (index as u32).wrapping_add(0x79be_91fc);
        bits ^= bits >> 16;
        bits = bits.wrapping_mul(0x7feb_352d);
        bits ^= bits >> 15;
        bits = bits.wrapping_mul(0x846c_a68b);
        bits ^= bits >> 16;
        (bits as u16 as i16 as i32) / 16
    };
    // Bound the peak and smooth adjacent samples before the 48 kHz expansion.
    ((noise(frame) + 2 * noise(frame - 1) + noise(frame - 2)) / 4) as i16
}

pub(super) struct CalibratedResponse {
    pub delay: usize,
    pub training_correlation: f64,
    pub validation_attenuation_db: f64,
    pub coefficients: [i16; PLAYBACK_FILTER_TAPS],
}

impl CalibratedResponse {
    pub fn usable(&self) -> bool {
        self.training_correlation >= 0.2 && self.validation_attenuation_db >= 3.0
    }
}

pub(super) fn calibrate(capture: &[i16], base: usize) -> CalibratedResponse {
    let mut reference_energy = 0.0;
    for i in BLOCK..TRAINING_END {
        reference_energy += f64::from(excitation(i)).powi(2);
    }
    let score = |shift: usize| {
        let mut observed_energy = 0.0;
        let mut cross = 0.0;
        for i in BLOCK..TRAINING_END {
            let observed = f64::from(capture[base + shift + i]);
            observed_energy += observed * observed;
            cross += observed * f64::from(excitation(i));
        }
        cross.abs() / (observed_energy * reference_energy).max(1.0).sqrt()
    };
    let (peak, correlation) = (0..=240)
        .map(|shift| (shift, score(shift)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    // Give the calibrated FIR a few frames for the leading acoustic arrival.
    let delay = peak.saturating_sub(12);
    let mut filter = [0.0; PLAYBACK_FILTER_TAPS];
    for _ in 0..ADAPTATION_PASSES {
        for i in 2 * BLOCK..TRAINING_END {
            let mut tap_input = [0.0; PLAYBACK_FILTER_TAPS];
            for (lag, input) in tap_input.iter_mut().enumerate() {
                *input = f64::from(excitation(i - lag));
            }
            let predicted: f64 = filter.iter().zip(tap_input).map(|(w, x)| w * x).sum();
            let energy: f64 = tap_input.iter().map(|x| x * x).sum();
            let error = f64::from(capture[base + delay + i]) - predicted;
            let step_size = 0.2 * error / (100_000.0 + energy);
            for (coefficient, tap) in filter.iter_mut().zip(tap_input) {
                *coefficient += step_size * tap;
            }
        }
    }
    let validation = |coefficients: &[i16; PLAYBACK_FILTER_TAPS]| {
        let mut raw_energy = 0.0;
        let mut residual_energy = 0.0;
        for i in TRAINING_END..CALIBRATION_END {
            let observed = f64::from(capture[base + delay + i]);
            let predicted = coefficients
                .iter()
                .enumerate()
                .map(|(lag, coefficient)| f64::from(*coefficient) * f64::from(excitation(i - lag)))
                .sum::<f64>()
                / 32768.0;
            raw_energy += observed * observed;
            residual_energy += (observed - predicted).powi(2);
        }
        10.0 * (raw_energy.max(1.0) / residual_energy.max(1.0)).log10()
    };
    let coefficients =
        filter.map(|value| (value * 32768.0).round().clamp(-32768.0, 32767.0) as i16);
    CalibratedResponse {
        delay,
        training_correlation: correlation,
        validation_attenuation_db: validation(&coefficients),
        coefficients,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independently_validates_a_stable_echo_fit() {
        const DELAY: usize = 71;
        let mut capture = [0; CALIBRATION_END + 241];
        for i in DELAY..capture.len() {
            capture[i] = excitation(i - DELAY) / 2;
        }
        let calibration = calibrate(&capture, 0);
        assert!(calibration.usable());
        assert_eq!(calibration.delay, DELAY - 12);
        assert!(calibration.validation_attenuation_db > 12.0);
    }

    #[test]
    fn rejects_a_training_fit_that_does_not_generalize_to_capture_validation() {
        const DELAY: usize = 71;
        let mut capture = [0; CALIBRATION_END + 241];
        for i in DELAY..capture.len() {
            let sample = excitation(i - DELAY) / 2;
            capture[i] = if i < TRAINING_END + DELAY {
                sample
            } else {
                -sample
            };
        }
        let calibration = calibrate(&capture, 0);
        assert!(calibration.training_correlation > 0.7);
        assert!(calibration.validation_attenuation_db < 0.0);
        assert!(!calibration.usable());
    }
}
