//! Fenced silent USB fixture for direct ALSA accepted writes and device status.

#[path = "../../../../targets/std/src/hosted_audio/render_reference/mod.rs"]
mod render_reference;

use conduit_audio::{check_pcm_position_cadence, PcmPositionCadence, PcmPositionObservation};
use conduit_core::{BootId, HostId, MonotonicClockIdentity, MonotonicInstant, TemporalScale};
use render_reference::{PlaybackRenderReference, RenderReferenceRefusal};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

const SAMPLE_RATE_HZ: u32 = 48_000;
const BLOCK: usize = 480;
const SUBMIT: u64 = 38_400;

unsafe extern "C" {
    fn open_speaker(handle: *mut *mut c_void) -> i32;
    fn close_speaker(handle: *mut c_void);
    fn write_speaker(handle: *mut c_void, samples: *const i16, frames: usize) -> i64;
    fn observe_speaker(handle: *mut c_void, delay: *mut i64, stamp: *mut u64) -> i32;
}

struct Speaker(NonNull<c_void>);

impl Speaker {
    fn open() -> Self {
        let mut pointer = std::ptr::null_mut();
        // The fixture opens the preflighted exact USB PCM device.
        let status = unsafe { open_speaker(&mut pointer) };
        assert_eq!(status, 0, "ALSA open or native initialization failed");
        Self(NonNull::new(pointer).expect("opened speaker handle"))
    }

    fn write(&self, frames: &[[i16; 2]]) -> usize {
        // Interleaved pairs are exactly the native selected stereo format.
        let count = unsafe { write_speaker(self.0.as_ptr(), frames.as_ptr().cast(), frames.len()) };
        assert!(
            (0..=frames.len() as i64).contains(&count),
            "ALSA write error {count}"
        );
        count as usize
    }

    fn observe(&self, accepted: u64) -> Option<(u64, u64)> {
        let mut delay = 0_i64;
        let mut stamp = 0_u64;
        // ALSA returns position and monotonic timestamp from one snapshot.
        match unsafe { observe_speaker(self.0.as_ptr(), &mut delay, &mut stamp) } {
            0 => None,
            1 => Some((
                accepted.checked_sub(u64::try_from(delay).unwrap()).unwrap(),
                stamp,
            )),
            error => panic!("ALSA status error {error} after {accepted} accepted frames"),
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        // This fixture owns the only handle and drops any remaining silence.
        unsafe { close_speaker(self.0.as_ptr()) };
    }
}

fn position(frame: u64, instant: &MonotonicInstant) -> PcmPositionObservation<'_> {
    PcmPositionObservation {
        stream_clock: 7,
        frame,
        instant,
        sample_rate_hz: SAMPLE_RATE_HZ,
        uncertainty_ns: 0,
    }
}

fn main() {
    assert_eq!(
        std::env::args().nth(1).as_deref(),
        Some("--authorize-silent-usb")
    );
    let clock = MonotonicClockIdentity::new(
        HostId::from("motherbrain/quiet-fixture"),
        BootId::from("motherbrain/quiet-fixture-boot"),
        "clock/monotonic".into(),
        TemporalScale::Nanoseconds,
        1,
        0,
    )
    .unwrap();
    let speaker = Speaker::open();
    // The fixture's bounded working memory is preallocated before any write.
    let mut storage = [[0; 2]; 32_768];
    let mut reference = PlaybackRenderReference::new(&mut storage, &clock, 7, 0).unwrap();
    let silence = [[0; 2]; BLOCK];
    let mut checked = [[7; 2]; BLOCK];
    let mut accepted = 0_u64;
    let mut released = 0_u64;
    let mut repeated = 0;
    let mut stale_timestamp_positions = 0;
    let mut discontinuities = 0;
    let mut first_moving = None;
    let mut previous: Option<(u64, MonotonicInstant)> = None;
    let deadline = Instant::now() + Duration::from_secs(3);

    while accepted < SUBMIT || released < 24_000 {
        assert!(
            Instant::now() < deadline,
            "bounded USB fixture exceeded deadline"
        );
        if accepted < SUBMIT {
            match reference.reserve(accepted, &silence) {
                Ok(pending) => {
                    let moved = speaker.write(pending.samples());
                    if moved > 0 {
                        pending.complete(moved).unwrap();
                        accepted += moved as u64;
                    }
                }
                Err(RenderReferenceRefusal::Full) => {}
                Err(error) => panic!("reserve exact speaker reference: {error:?}"),
            }
        }
        if let Some((frame, stamp)) = speaker.observe(accepted) {
            let instant = MonotonicInstant::new(stamp, clock.clone()).unwrap();
            if let Some((last_frame, last_instant)) = &previous {
                if last_instant.ticks() == stamp {
                    if *last_frame == frame {
                        repeated += 1;
                    } else {
                        // Some USB status calls update delay against a held
                        // timestamp. Their new pointer has no fresh time anchor.
                        stale_timestamp_positions += 1;
                    }
                    std::thread::sleep(Duration::from_micros(400));
                    continue;
                }
                match check_pcm_position_cadence(
                    position(*last_frame, last_instant),
                    position(frame, &instant),
                    250_000,
                ) {
                    Ok(PcmPositionCadence::Advanced) => {
                        first_moving.get_or_insert(frame);
                        reference
                            .observe_progress(position(frame, &instant))
                            .unwrap();
                        while released < frame {
                            let count = (frame - released).min(BLOCK as u64) as usize;
                            reference
                                .copy_observed(released, &mut checked[..count])
                                .unwrap();
                            assert_eq!(checked[..count], silence[..count]);
                            released += count as u64;
                            reference.retire_before(released).unwrap();
                        }
                    }
                    Ok(PcmPositionCadence::Repeated) => repeated += 1,
                    Err(_) => discontinuities += 1,
                }
            }
            previous = Some((frame, instant));
        }
        std::thread::sleep(Duration::from_micros(400));
    }
    assert!(released < accepted);
    assert_eq!(
        reference.copy_observed(released, &mut checked[..1]),
        Err(RenderReferenceRefusal::Unobserved)
    );
    reference.mark_lost();
    assert_eq!(
        reference.copy_observed(released, &mut checked[..1]),
        Err(RenderReferenceRefusal::Lost)
    );
    drop(speaker);
    println!(
        "{{\"accepted_frames\":{accepted},\"observed_frames\":{released},\"first_qualified_cursor\":{},\"duplicate_statuses\":{repeated},\"stale_timestamp_positions\":{stale_timestamp_positions},\"phase_discontinuities\":{discontinuities},\"raw_audio_retained\":false}}",
        first_moving.unwrap()
    );
}
