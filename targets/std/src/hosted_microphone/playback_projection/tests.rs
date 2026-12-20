use super::*;
use conduit_core::{BootId, HostId, MonotonicClockIdentity, MonotonicInstant, TemporalScale};

fn fixture_clock() -> MonotonicClockIdentity {
    MonotonicClockIdentity::new(
        HostId::from("host/paired-audio"),
        BootId::from("boot/current"),
        "clock/monotonic".into(),
        TemporalScale::Nanoseconds,
        1,
        0,
    )
    .unwrap()
}

fn prepared() -> PreparedPlaybackProjection {
    let mut coefficients = [0; PLAYBACK_FILTER_TAPS];
    coefficients[PLAYBACK_FILTER_TAPS - 1] = 16384;
    PreparedPlaybackProjection::new(
        7,
        8,
        PcmRenderAlignmentBounds {
            acoustic_delay_ns: 4_500_000,
            acoustic_uncertainty_ns: 0,
            maximum_anchor_distance_frames: 600,
            maximum_uncertainty_frames: 2,
        },
        coefficients,
    )
    .unwrap()
}

fn observed(
    stream_clock: u64,
    frame: u64,
    rate: u32,
    instant: &MonotonicInstant,
) -> PcmPositionObservation<'_> {
    PcmPositionObservation {
        stream_clock,
        frame,
        instant,
        sample_rate_hz: rate,
        uncertainty_ns: 0,
    }
}

#[test]
fn projects_only_observed_stereo_into_mono_and_preserves_overlapping_pcm() {
    let clock = fixture_clock();
    let capture_start = MonotonicInstant::new(1_000_000_000, clock.clone()).unwrap();
    let capture = observed(8, 0, CAPTURE_RATE, &capture_start);
    let mut state = prepared();
    let mut storage = [[0; 2]; 480];
    let mut render = PlaybackRenderReference::new(&mut storage, &clock, 7, 0).unwrap();
    let pcm = [[1250, 1150]; 480];
    let external = core::array::from_fn::<_, 160, _>(|i| i as i16 - 80);
    let raw = external.map(|sample| sample + 600);
    let mut output = [0; 160];

    for block in 0..3 {
        let first = block * 480;
        let end = first + 480;
        let device_time =
            MonotonicInstant::new(1_000_000_000 + (block + 1) * 10_000_000, clock.clone()).unwrap();
        let cursor = observed(7, end, PLAYBACK_RATE, &device_time);
        let capture_frame = 72 + block * 160;
        render.reserve(first, &pcm).unwrap().complete(480).unwrap();
        if block == 0 {
            let window = ObservedPlaybackWindow {
                retained: &render,
                first_frame: first,
                playback: cursor,
                capture,
            };
            assert_eq!(
                state.project(8, capture_frame, &raw, Some(window), &mut output),
                Ok(PlaybackProjectionOutcome::ReferenceRefused(
                    RenderReferenceRefusal::Unobserved
                ))
            );
            assert_eq!(output, raw);
        }
        render.observe_progress(cursor).unwrap();
        let window = ObservedPlaybackWindow {
            retained: &render,
            first_frame: first,
            playback: cursor,
            capture,
        };
        let expected = if block < 2 {
            RecognitionProjectionOutcome::WarmingUp
        } else {
            RecognitionProjectionOutcome::Projected
        };
        assert_eq!(
            state.project(8, capture_frame, &raw, Some(window), &mut output),
            Ok(PlaybackProjectionOutcome::Recognition(expected))
        );
        assert_eq!(output, if block < 2 { raw } else { external });
        render.retire_before(end).unwrap();
    }
    assert_eq!(raw, external.map(|sample| sample + 600));
}

#[test]
fn refuses_pcm_from_a_different_render_stream_even_with_matching_observation_fields() {
    let clock = fixture_clock();
    let time = MonotonicInstant::new(1_000_000_000, clock.clone()).unwrap();
    let mut state = prepared();
    let mut storage = [[0; 2]; 3];
    let mut unrelated = PlaybackRenderReference::new(&mut storage, &clock, 11, 0).unwrap();
    unrelated
        .reserve(0, &[[123; 2]; 3])
        .unwrap()
        .complete(3)
        .unwrap();
    unrelated
        .observe_progress(observed(11, 3, PLAYBACK_RATE, &time))
        .unwrap();
    let raw = [77];
    let mut output = [0];
    let window = ObservedPlaybackWindow {
        retained: &unrelated,
        first_frame: 0,
        playback: observed(7, 3, PLAYBACK_RATE, &time),
        capture: observed(8, 0, CAPTURE_RATE, &time),
    };
    assert_eq!(
        state.project(8, 71, &raw, Some(window), &mut output),
        Ok(PlaybackProjectionOutcome::ReferenceRefused(
            RenderReferenceRefusal::InvalidStream
        ))
    );
    assert_eq!(output, raw);
}

#[test]
fn refuses_retained_pcm_from_another_boot_even_when_both_new_observations_agree() {
    let current = fixture_clock();
    let old = MonotonicClockIdentity::new(
        current.host_id().clone(),
        BootId::from("boot/old"),
        current.basis_id().into(),
        current.scale(),
        current.resolution_ticks(),
        current.uncertainty_ticks(),
    )
    .unwrap();
    let time = MonotonicInstant::new(1_000_000_000, current.clone()).unwrap();
    let mut storage = [[0; 2]; 3];
    let stale = PlaybackRenderReference::new(&mut storage, &old, 7, 0).unwrap();
    let mut state = prepared();
    let mut output = [0];
    let raw = [77];
    let window = ObservedPlaybackWindow {
        retained: &stale,
        first_frame: 0,
        playback: observed(7, 3, PLAYBACK_RATE, &time),
        capture: observed(8, 0, CAPTURE_RATE, &time),
    };
    assert_eq!(
        state.project(8, 71, &raw, Some(window), &mut output),
        Ok(PlaybackProjectionOutcome::ReferenceRefused(
            RenderReferenceRefusal::WrongClock
        ))
    );
    assert_eq!(output, raw);
}
