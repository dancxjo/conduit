//! Fenced loopback fixture joining native render custody and raw PCM recognition.

mod acoustic_fit;
mod live_capture;
mod live_face;
mod live_output;
mod live_overlap;
mod live_turn;

use conduit_std_host::hosted_audio::{PlaybackRenderReference, RenderReferenceRefusal};
use conduit_std_host::hosted_microphone::{
    ObservedPlaybackWindow, PlaybackProjectionOutcome, PreparedPlaybackProjection,
    RecognitionProjectionOutcome, PLAYBACK_FILTER_TAPS,
};

use conduit_audio::{
    align_pcm_render_frame, check_pcm_position_cadence, PcmPositionCadence, PcmPositionObservation,
    PcmRenderAlignmentBounds,
};
use conduit_core::{BootId, HostId, MonotonicClockIdentity, MonotonicInstant, TemporalScale};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const OUTPUT_FRAMES: usize = 38_400;
const OVERLAP_OUTPUT_FRAMES: usize = 48_000;
const INPUT_FRAMES: usize = 16_000;
const OVERLAP_INPUT_FRAMES: usize = 48_000;
const SPOKEN_INPUT_FRAMES: usize = 64_000;
const MAXIMUM_SPEECH_FRAMES: usize = 28_800;
const SPOKEN_START: usize = 6_400;
const SPOKEN_TAIL: usize = 2_400;
const BLOCK: usize = 160;
const OUTPUT_STREAM: u64 = 7;
const INPUT_STREAM: u64 = 8;

unsafe extern "C" {
    fn open_speaker(handle: *mut *mut c_void) -> i32;
    fn open_usb_capture(handle: *mut *mut c_void) -> i32;
    fn open_loopback_speaker(handle: *mut *mut c_void) -> i32;
    fn open_loopback_capture(handle: *mut *mut c_void) -> i32;
    fn close_speaker(handle: *mut c_void);
    fn write_speaker(handle: *mut c_void, samples: *const i16, frames: usize) -> i64;
    fn read_capture(handle: *mut c_void, samples: *mut i16, frames: usize) -> i64;
    fn observe_speaker(handle: *mut c_void, delay: *mut i64, stamp: *mut u64) -> i32;
    fn observe_capture(handle: *mut c_void, available: *mut u64, stamp: *mut u64) -> i32;
}

struct FixturePcm(NonNull<c_void>);

impl FixturePcm {
    fn open(open: unsafe extern "C" fn(*mut *mut c_void) -> i32) -> Self {
        let mut pointer = std::ptr::null_mut();
        assert_eq!(
            unsafe { open(&mut pointer) },
            0,
            "open exact loopback endpoint"
        );
        Self(NonNull::new(pointer).unwrap())
    }
}

impl Drop for FixturePcm {
    fn drop(&mut self) {
        unsafe { close_speaker(self.0.as_ptr()) };
    }
}

#[derive(Clone)]
struct PositionPair {
    previous: Option<(u64, MonotonicInstant)>,
    qualified: Option<(u64, MonotonicInstant)>,
    stream: u64,
    rate: u32,
}

impl PositionPair {
    fn new(stream: u64, rate: u32) -> Self {
        Self {
            previous: None,
            qualified: None,
            stream,
            rate,
        }
    }

    fn position<'a>(
        &self,
        frame: u64,
        instant: &'a MonotonicInstant,
    ) -> PcmPositionObservation<'a> {
        PcmPositionObservation {
            stream_clock: self.stream,
            frame,
            instant,
            sample_rate_hz: self.rate,
            uncertainty_ns: 0,
        }
    }

    fn sample(&mut self, frame: u64, instant: MonotonicInstant) -> bool {
        let mut advance = false;
        if let Some((old_frame, old_time)) = &self.previous {
            // A new clock stamp without frame progress cannot reanchor a
            // capture position; the loopback plug reports cached positions.
            if old_time.ticks() == instant.ticks() || *old_frame == frame {
                return false;
            }
            advance = check_pcm_position_cadence(
                self.position(*old_frame, old_time),
                self.position(frame, &instant),
                750_000,
            ) == Ok(PcmPositionCadence::Advanced);
        }
        if advance {
            self.qualified = Some((frame, instant.clone()));
        }
        self.previous = Some((frame, instant));
        advance
    }

    fn try_qualified(&self) -> Option<PcmPositionObservation<'_>> {
        let (frame, instant) = self.qualified.as_ref()?;
        Some(self.position(*frame, instant))
    }

    fn qualified(&self) -> PcmPositionObservation<'_> {
        self.try_qualified().unwrap_or_else(|| {
            panic!(
                "stream {} has no qualified PCM device position",
                self.stream
            )
        })
    }
}

fn excitation(index: usize) -> i16 {
    if index < BLOCK {
        return 0;
    }
    let t = (index - BLOCK) as f64 / 16_000.0;
    (3300.0 * (std::f64::consts::TAU * (193.0 * t + 290.0 * t * t)).sin()) as i16
}

fn wall_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

fn main() -> std::io::Result<()> {
    let (acoustic, overlap, spoken, turn, reply, follow_up) =
        match std::env::args().nth(1).as_deref() {
            Some("--authorize-isolated-loopback") => (false, false, false, false, false, false),
            Some("--authorize-brief-usb-acoustic") => (true, false, false, false, false, false),
            Some("--authorize-usb-overlap-comparison") => (true, true, false, false, false, false),
            Some("--authorize-usb-spoken-overlap") => (true, true, true, false, false, false),
            Some("--authorize-usb-spoken-turn") => (true, true, true, true, false, false),
            Some("--authorize-usb-spoken-reply") => (true, true, true, true, true, false),
            Some("--authorize-usb-spoken-follow-up") => (true, true, true, true, true, true),
            _ => panic!("fixture requires explicit authority for its audio route"),
        };
    if overlap {
        let output = std::fs::read_link("/proc/self/fd/1").expect("fixture output pipe");
        assert!(
            output.to_string_lossy().starts_with("pipe:["),
            "overlap PCM must stream directly into the recognition harness"
        );
    }
    // This fixture accepts synthesized mono 16 kHz signed LE input only.
    // Buffer it before opening either physical endpoint. Captured audio still
    // leaves only through the paired output pipe, never through a file.
    let spoken_samples = if spoken {
        use std::io::Read;
        let bytes = if turn {
            live_turn::read_packet(&mut std::io::stdin().lock(), MAXIMUM_SPEECH_FRAMES * 2).unwrap()
        } else {
            let mut bytes = Vec::new();
            std::io::stdin()
                .lock()
                .take((MAXIMUM_SPEECH_FRAMES * 2 + 1) as u64)
                .read_to_end(&mut bytes)
                .unwrap();
            bytes
        };
        assert!((16_000..=MAXIMUM_SPEECH_FRAMES * 2).contains(&bytes.len()));
        assert_eq!(bytes.len() % 2, 0);
        bytes
            .chunks_exact(2)
            .map(|s| i16::from_le_bytes([s[0], s[1]]))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let stimulus = if acoustic {
        acoustic_fit::excitation
    } else {
        excitation
    };
    let device = if acoustic {
        "motherbrain/USB"
    } else {
        "PeteFixture/subdev1"
    };
    let clock = MonotonicClockIdentity::new(
        HostId::from("motherbrain/loopback-fixture"),
        BootId::from("motherbrain/loopback-fixture-boot"),
        "clock/monotonic".into(),
        TemporalScale::Nanoseconds,
        1,
        0,
    )
    .unwrap();
    let mut reply = reply.then(live_output::FixtureSpeechOutput::prepare);
    let mut recognition_pcm = turn.then(|| Vec::with_capacity(SPOKEN_INPUT_FRAMES * 2));
    let speaker = FixturePcm::open(if acoustic {
        open_speaker
    } else {
        open_loopback_speaker
    });
    let microphone = FixturePcm::open(if acoustic {
        open_usb_capture
    } else {
        open_loopback_capture
    });
    let mut retained = [[0_i16; 2]; OVERLAP_OUTPUT_FRAMES];
    let output_frames = if spoken {
        3 * (SPOKEN_START + spoken_samples.len() + SPOKEN_TAIL)
    } else if overlap {
        OVERLAP_OUTPUT_FRAMES
    } else {
        OUTPUT_FRAMES
    };
    let mut rendering =
        PlaybackRenderReference::new(&mut retained, &clock, OUTPUT_STREAM, 0).unwrap();
    let mut raw = [0_i16; SPOKEN_INPUT_FRAMES];
    let capture_frames = if spoken {
        SPOKEN_INPUT_FRAMES
    } else if overlap {
        OVERLAP_INPUT_FRAMES
    } else {
        INPUT_FRAMES
    };
    let stop_observing_frame = if spoken {
        output_frames as u64 - 3000
    } else if overlap {
        45_000
    } else {
        32_000
    };
    let reference_end = if spoken {
        stop_observing_frame - 480
    } else {
        88 * 480
    };
    let mut speech_started = false;
    let mut speech_finished = false;
    let mut live = None;
    let stdout = std::io::stdout();
    let mut pipe = std::io::BufWriter::with_capacity(BLOCK * 4, stdout.lock());
    let mut output_pair = PositionPair::new(OUTPUT_STREAM, 48_000);
    let mut capture_pair = PositionPair::new(INPUT_STREAM, 16_000);
    let mut accepted = 0;
    let mut consumed = 0;
    let deadline = Instant::now() + Duration::from_secs(6);

    while consumed < capture_frames || accepted < output_frames {
        assert!(Instant::now() < deadline, "loopback stream stalled");
        if accepted < output_frames {
            let count = (output_frames - accepted).min(480);
            let stereo: [[i16; 2]; 480] = std::array::from_fn(|index| {
                let input = (accepted + index) / 3;
                let value = if spoken && input >= SPOKEN_START {
                    spoken_samples
                        .get(input - SPOKEN_START)
                        .copied()
                        .unwrap_or(0)
                } else {
                    stimulus(input)
                };
                [value; 2]
            });
            let reservation = rendering
                .reserve(accepted as u64, &stereo[..count])
                .unwrap();
            let wrote = unsafe {
                write_speaker(
                    speaker.0.as_ptr(),
                    reservation.samples().as_ptr().cast(),
                    count,
                )
            };
            assert!((0..=count as i64).contains(&wrote), "native output {wrote}");
            if wrote > 0 {
                reservation.complete(wrote as usize).unwrap();
                accepted += wrote as usize;
            }
        }

        if output_pair
            .qualified
            .as_ref()
            .is_none_or(|(f, _)| *f < stop_observing_frame)
        {
            let mut delay = 0_i64;
            let mut stamp = 0_u64;
            let status = unsafe { observe_speaker(speaker.0.as_ptr(), &mut delay, &mut stamp) };
            assert!(
                status >= 0,
                "native output status {status}, accepted {accepted}"
            );
            if status == 1 {
                let cursor = (accepted as u64)
                    .checked_sub(u64::try_from(delay).unwrap())
                    .unwrap();
                let instant = MonotonicInstant::new(stamp, clock.clone()).unwrap();
                if output_pair.sample(cursor, instant) {
                    rendering.observe_progress(output_pair.qualified()).unwrap();
                    if spoken && !speech_started && cursor >= (SPOKEN_START * 3) as u64 {
                        speech_started = true;
                        eprintln!("SPOKEN_RENDER_START {} {}", wall_millis(), cursor);
                    }
                    if spoken
                        && !speech_finished
                        && cursor >= ((SPOKEN_START + spoken_samples.len()) * 3) as u64
                    {
                        speech_finished = true;
                        eprintln!("SPOKEN_RENDER_END {} {}", wall_millis(), cursor);
                    }
                    if overlap && cursor >= stop_observing_frame {
                        eprintln!("OVERLAP_RENDER_END {} {}", wall_millis(), cursor);
                    }
                }
            }
        }

        if consumed < capture_frames {
            let count = (capture_frames - consumed).min(BLOCK);
            let read =
                unsafe { read_capture(microphone.0.as_ptr(), raw[consumed..].as_mut_ptr(), count) };
            assert!((0..=count as i64).contains(&read), "native input {read}");
            consumed += read as usize;
            let mut queued = 0_u64;
            let mut stamp = 0_u64;
            let status = unsafe { observe_capture(microphone.0.as_ptr(), &mut queued, &mut stamp) };
            assert!(status >= 0, "native input status {status}");
            if status == 1 && consumed <= INPUT_FRAMES {
                let instant = MonotonicInstant::new(stamp, clock.clone()).unwrap();
                capture_pair.sample(consumed as u64 + queued, instant);
            }
        }
        if overlap {
            if live.is_none() {
                live = live_overlap::LiveOverlap::try_prepare(
                    &raw[..consumed],
                    &output_pair,
                    &capture_pair,
                    reference_end,
                )?;
                if let Some(live) = live.as_mut() {
                    live.set_recognition_pcm(recognition_pcm.take());
                    eprintln!("OVERLAP_READY {}", wall_millis());
                }
            }
            if let Some(live) = live.as_mut() {
                let cursor = output_pair.qualified().frame;
                live.pump(&raw[..consumed], &mut rendering, cursor, false, &mut pipe)
                    .unwrap();
            }
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    drop(speaker);

    if overlap {
        assert!(!spoken || (speech_started && speech_finished));
        use std::io::Write;
        let mut live = live.expect("prepared overlap calibration");
        live.pump(
            &raw[..consumed],
            &mut rendering,
            output_pair.qualified().frame,
            true,
            &mut pipe,
        )
        .unwrap();
        pipe.flush().unwrap();
        drop(pipe);
        live.finish(reply.as_mut(), &microphone, follow_up)?;
        rendering.mark_lost();
        return Ok(());
    }
    drop(pipe);
    drop(microphone);
    let output = output_pair.qualified();
    let capture = capture_pair.qualified();
    let mut bounds = PcmRenderAlignmentBounds {
        acoustic_delay_ns: 0,
        acoustic_uncertainty_ns: 0,
        maximum_anchor_distance_frames: 50_000,
        maximum_uncertainty_frames: 2,
    };
    let physical_prediction =
        align_pcm_render_frame(output, capture, (OUTPUT_STREAM, INPUT_STREAM), 0, bounds)
            .unwrap()
            .capture_frame as i64;
    let mut coefficients = [0; PLAYBACK_FILTER_TAPS];
    let (shift, calibration_correlation, holdout_start, minimum_blocks, minimum_attenuation) =
        if acoustic {
            let fit = acoustic_fit::calibrate(&raw, physical_prediction.try_into().unwrap());
            if !fit.usable() {
                println!(
                    "{{\"device\":\"{device}\",\"calibrated_offset_capture_frames\":{},\"training_correlation\":{:.3},\"calibration_validation_db\":{:.2},\"qualified\":false,\"raw_audio_retained\":false}}",
                    fit.delay, fit.training_correlation, fit.validation_attenuation_db,
                );
                panic!("acoustic fit rejected before projecting recognition PCM");
            }
            coefficients = fit.coefficients;
            (fit.delay, fit.training_correlation, 25, 28, 6.0)
        } else {
            // Digital calibration precedes the holdout and only estimates offset.
            let alignment_score = |shift: i64| -> i64 {
                (BLOCK..9 * BLOCK)
                    .map(|i| {
                        let slot = (i as i64 + physical_prediction + shift) as usize;
                        i64::from(raw[slot]) * i64::from(excitation(i))
                    })
                    .sum()
            };
            let shift = (-128..=128)
                .max_by_key(|shift| alignment_score(*shift))
                .unwrap();
            assert!(alignment_score(shift) > 1_000_000_000);
            assert!(shift >= 0, "loopback scope needs signed correction {shift}");
            coefficients[PLAYBACK_FILTER_TAPS - 1] = i16::MAX;
            (shift as usize, 1.0, 12, 40, 8.0)
        };
    bounds.acoustic_delay_ns = shift as u64 * 62_500;
    if acoustic {
        if !overlap {
            acoustic_fit::inspect_holdout(
                &raw,
                physical_prediction as usize + shift,
                &coefficients,
            );
        }
        // Calibration indexes by lag from the newest sample. The runtime FIR
        // consumes coefficients in chronological sample order.
        coefficients.reverse();
        // The exact acoustic onset is only located to about one sample.
        // Bound the independent timing uncertainty in the held-out stage.
        bounds.acoustic_uncertainty_ns = 62_500;
    }

    let mut projection =
        PreparedPlaybackProjection::new(OUTPUT_STREAM, INPUT_STREAM, bounds, coefficients).unwrap();
    let mut derived = [0_i16; BLOCK];
    let mut raw_energy = 0_u64;
    let mut derived_energy = 0_u64;
    let mut projected_blocks = 0;
    let mut unprojected_blocks = 0;
    let mut warming_blocks = 0;
    let mut phase_corrected_blocks = 0;
    for block in holdout_start..55 {
        let first = (block * BLOCK * 3) as u64;
        let alignment = align_pcm_render_frame(
            output,
            capture,
            (OUTPUT_STREAM, INPUT_STREAM),
            first,
            bounds,
        )
        .unwrap();
        let capture_index = alignment.capture_frame as usize;
        let mic = &raw[capture_index..capture_index + BLOCK];
        let observed = ObservedPlaybackWindow {
            retained: &rendering,
            first_frame: first,
            playback: output,
            capture,
        };
        let outcome = projection
            .project(
                INPUT_STREAM,
                alignment.capture_frame,
                mic,
                Some(observed),
                &mut derived,
            )
            .unwrap();
        match outcome {
            PlaybackProjectionOutcome::Recognition(RecognitionProjectionOutcome::WarmingUp) => {
                warming_blocks += 1;
                continue;
            }
            PlaybackProjectionOutcome::Recognition(RecognitionProjectionOutcome::Projected) => {
                projected_blocks += 1;
            }
            PlaybackProjectionOutcome::Recognition(
                RecognitionProjectionOutcome::PhaseCorrected { .. },
            ) => {
                projected_blocks += 1;
                phase_corrected_blocks += 1;
            }
            _ => {
                unprojected_blocks += 1;
                assert_eq!(derived, mic);
            }
        }
        raw_energy += mic.iter().map(|&s| i64::from(s).pow(2) as u64).sum::<u64>();
        derived_energy += derived
            .iter()
            .map(|&s| i64::from(s).pow(2) as u64)
            .sum::<u64>();
    }
    let attenuation_db = 10.0 * (raw_energy as f64 / derived_energy.max(1) as f64).log10();
    let qualified = projected_blocks >= minimum_blocks
        && attenuation_db >= minimum_attenuation
        && calibration_correlation >= 0.2;
    let mut tail = [[0_i16; 2]];
    assert_eq!(
        rendering.copy_observed(output.frame, &mut tail),
        Err(RenderReferenceRefusal::Unobserved)
    );
    rendering.retire_before(output.frame).unwrap();
    assert_eq!(
        rendering.copy_observed(0, &mut tail),
        Err(RenderReferenceRefusal::Retired)
    );
    rendering.mark_lost();
    assert_eq!(
        rendering.copy_observed(0, &mut tail),
        Err(RenderReferenceRefusal::Lost)
    );
    println!(
        "{{\"device\":\"{device}\",\"accepted_frames\":{accepted},\"observed_output_frames\":{},\"raw_capture_frames\":{consumed},\"calibrated_offset_capture_frames\":{shift},\"projected_holdout_blocks\":{projected_blocks},\"unprojected_holdout_blocks\":{unprojected_blocks},\"warming_blocks\":{warming_blocks},\"phase_corrected_blocks\":{phase_corrected_blocks},\"holdout_attenuation_db\":{attenuation_db:.2},\"calibration_correlation\":{calibration_correlation:.3},\"qualified\":{qualified},\"raw_audio_retained\":false}}",
        output.frame,
    );
    assert!(
        qualified,
        "held-out acoustic projection did not meet its fixture bounds"
    );
    Ok(())
}
