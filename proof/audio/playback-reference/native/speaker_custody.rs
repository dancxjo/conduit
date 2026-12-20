//! Fenced silent USB fixture for direct ALSA accepted writes and device status.

use conduit_audio::{check_pcm_position_cadence, PcmPositionCadence, PcmPositionObservation};
use conduit_core::{
    BootId, HostId, MonotonicClockIdentity, MonotonicInstant, OfferGeneration, TemporalScale,
};
use conduit_std_host::hosted_audio::{
    discover_alsa_playback, HostedPlaybackSelection, NativeAlsaRefusal, NativeAlsaWrite,
    PlaybackRenderReference, PreparedNativeAlsaPlayback, RenderReferenceRefusal,
};
use std::path::Path;
use std::time::{Duration, Instant};

const SAMPLE_RATE_HZ: u32 = 48_000;
const BLOCK: usize = 480;
const SUBMIT: u64 = 38_400;

fn parse_digest(value: &str) -> [u8; 32] {
    assert_eq!(value.len(), 64);
    std::array::from_fn(|index| u8::from_str_radix(&value[2 * index..2 * index + 2], 16).unwrap())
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
    let mut args = std::env::args().skip(1);
    assert_eq!(args.next().as_deref(), Some("--authorize-silent-usb"));
    let library_path = args.next().unwrap();
    let hash = parse_digest(&args.next().unwrap());
    assert!(args.next().is_none());
    let clock = MonotonicClockIdentity::new(
        HostId::from("motherbrain/quiet-fixture"),
        BootId::from("motherbrain/quiet-fixture-boot"),
        "clock/monotonic".into(),
        TemporalScale::Nanoseconds,
        1,
        0,
    )
    .unwrap();
    let selected = discover_alsa_playback()
        .unwrap()
        .into_iter()
        .find(|device| device.card_id == "Device" && device.device == 0)
        .expect("exact quiet fixture USB playback device");
    let selection = HostedPlaybackSelection::from_observation(
        selected,
        clock.boot_id().clone(),
        OfferGeneration(1),
    );
    assert!(matches!(
        PreparedNativeAlsaPlayback::prepare(selection.clone(), Path::new(&library_path), [0; 32]),
        Err(NativeAlsaRefusal::LibraryIdentityMismatch),
    ));
    let prepared =
        PreparedNativeAlsaPlayback::prepare(selection, Path::new(&library_path), hash).unwrap();
    let mut speaker = prepared.open_selected().unwrap();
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
                    if let NativeAlsaWrite::Accepted(moved) =
                        speaker.poll_write(pending.samples()).unwrap()
                    {
                        pending.complete(moved).unwrap();
                        accepted += moved as u64;
                    }
                }
                Err(RenderReferenceRefusal::Full) => {}
                Err(error) => panic!("reserve exact speaker reference: {error:?}"),
            }
        }
        if let Some(candidate) = speaker.poll_position().unwrap() {
            let frame = candidate.device_frame;
            let stamp = candidate.monotonic_ns;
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
