use super::*;
use conduit_core::{BootId, HostId, MonotonicInstant};

fn clock(boot: &str) -> MonotonicClockIdentity {
    MonotonicClockIdentity::new(
        HostId::from("host/speaker"),
        BootId::from(boot),
        "clock/monotonic".into(),
        TemporalScale::Nanoseconds,
        1,
        0,
    )
    .unwrap()
}

fn progress(instant: &MonotonicInstant, frame: u64) -> PcmPositionObservation<'_> {
    PcmPositionObservation {
        stream_clock: 7,
        frame,
        instant,
        sample_rate_hz: 48_000,
        uncertainty_ns: 0,
    }
}

#[test]
fn short_write_only_exposes_accepted_prefix_after_observed_progress() {
    let scope = clock("boot/current");
    let stamp = MonotonicInstant::new(1000, scope.clone()).unwrap();
    let mut storage = [[0; 2]; 8];
    let mut render = PlaybackRenderReference::new(&mut storage, &scope, 7, 0).unwrap();
    let pcm = [[1, 9], [2, 8], [3, 7], [4, 6]];
    let pending = render.reserve(0, &pcm).unwrap();
    assert_eq!(pending.samples(), pcm);
    pending.complete(2).unwrap();
    let mut result = [[89; 2]; 2];
    assert_eq!(
        render.copy_observed(0, &mut result),
        Err(RenderReferenceRefusal::Unobserved)
    );
    assert_eq!(result, [[89; 2]; 2]);
    assert_eq!(
        render.observe_progress(progress(&stamp, 3)),
        Err(RenderReferenceRefusal::BeyondAccepted)
    );
    render.observe_progress(progress(&stamp, 2)).unwrap();
    assert_eq!(render.copy_observed(0, &mut result), Ok(()));
    assert_eq!(result, [[1, 9], [2, 8]]);
    assert_eq!(
        render.copy_observed(2, &mut result),
        Err(RenderReferenceRefusal::Unobserved)
    );
}

#[test]
fn reference_pressure_blocks_overwrite_until_explicit_retirement() {
    let scope = clock("boot/current");
    let first_stamp = MonotonicInstant::new(1000, scope.clone()).unwrap();
    let second_stamp = MonotonicInstant::new(2000, scope.clone()).unwrap();
    let mut storage = [[0; 2]; 4];
    let mut render = PlaybackRenderReference::new(&mut storage, &scope, 7, 3).unwrap();
    let first = [[11, 21], [12, 22], [13, 23], [14, 24]];
    let next = [[31, 41], [32, 42]];
    render.reserve(3, &first).unwrap().complete(4).unwrap();
    assert!(matches!(
        render.reserve(7, &next),
        Err(RenderReferenceRefusal::Full)
    ));
    render.observe_progress(progress(&first_stamp, 5)).unwrap();
    assert_eq!(
        render.retire_before(6),
        Err(RenderReferenceRefusal::Unobserved)
    );
    render.retire_before(5).unwrap();

    // Drop a reservation before I/O completes, then reserve the same range.
    let cancelled = render.reserve(7, &next).unwrap();
    assert_eq!(cancelled.samples(), next);
    drop(cancelled);
    render.reserve(7, &next).unwrap().complete(2).unwrap();
    render.observe_progress(progress(&second_stamp, 9)).unwrap();
    let mut output = [[0; 2]; 4];
    assert_eq!(render.copy_observed(5, &mut output), Ok(()));
    assert_eq!(output, [[13, 23], [14, 24], [31, 41], [32, 42]]);
    assert_eq!(
        render.copy_observed(4, &mut output),
        Err(RenderReferenceRefusal::Retired)
    );
}

#[test]
fn stale_boot_future_cursor_and_stream_loss_never_yield_reference_pcm() {
    let scope = clock("boot/current");
    let good = MonotonicInstant::new(1000, scope.clone()).unwrap();
    let old = MonotonicInstant::new(1000, clock("boot/old")).unwrap();
    let mut storage = [[0; 2]; 8];
    let mut render = PlaybackRenderReference::new(&mut storage, &scope, 7, 0).unwrap();
    let audio = [[1, 2]; 2];
    render.reserve(0, &audio).unwrap().complete(2).unwrap();
    assert_eq!(
        render.observe_progress(progress(&old, 2)),
        Err(RenderReferenceRefusal::WrongClock)
    );
    render.observe_progress(progress(&good, 1)).unwrap();
    assert_eq!(
        render.observe_progress(progress(&good, 2)),
        Err(RenderReferenceRefusal::CursorRegressed)
    );
    render.mark_lost();
    let mut output = [[7, 9]];
    assert_eq!(
        render.copy_observed(0, &mut output),
        Err(RenderReferenceRefusal::Lost)
    );
    assert_eq!(output, [[7, 9]]);
}

#[test]
fn observed_stereo_render_can_project_mono_recognition_without_editing_raw_capture() {
    use crate::hosted_microphone::{
        AlignedPlayback, PreparedRecognitionProjection, RecognitionProjectionOutcome,
        PLAYBACK_FILTER_TAPS,
    };
    use conduit_audio::{align_pcm_render_frame, PcmRenderAlignmentBounds};

    let scope = clock("boot/current");
    let capture_start = MonotonicInstant::new(1_000_000_000, scope.clone()).unwrap();
    let capture = PcmPositionObservation {
        stream_clock: 8,
        frame: 0,
        instant: &capture_start,
        sample_rate_hz: 16_000,
        uncertainty_ns: 0,
    };
    let mut coefficients = [0; PLAYBACK_FILTER_TAPS];
    coefficients[PLAYBACK_FILTER_TAPS - 1] = 16384;
    let mut recognition = PreparedRecognitionProjection::new(8, 7, 2, coefficients).unwrap();
    let mut storage = [[0; 2]; 480];
    let mut render = PlaybackRenderReference::new(&mut storage, &scope, 7, 0).unwrap();
    let pcm = [[1200; 2]; 480];
    let mut reference = [[0; 2]; 480];
    let external = core::array::from_fn::<_, 160, _>(|i| i as i16 - 80);
    let raw = external.map(|sample| sample + 600);
    let mut output = [0; 160];

    for block in 0..3 {
        let first = block * 480;
        let end = first + 480;
        let observed =
            MonotonicInstant::new(1_000_000_000 + (block + 1) * 10_000_000, scope.clone()).unwrap();
        render.reserve(first, &pcm).unwrap().complete(480).unwrap();
        assert_eq!(
            render.copy_observed(first, &mut reference),
            Err(RenderReferenceRefusal::Unobserved)
        );
        let cursor = progress(&observed, end);
        render.observe_progress(cursor).unwrap();
        render.copy_observed(first, &mut reference).unwrap();

        // The fixture uses equal stereo channels and samples constant across
        // each exact group of three frames; no general resampler is inferred.
        let mono = core::array::from_fn::<_, 160, _>(|i| {
            let [left, right] = reference[3 * i];
            (i32::from(left) + i32::from(right)).div_euclid(2) as i16
        });
        let alignment = align_pcm_render_frame(
            cursor,
            capture,
            (7, 8),
            first,
            PcmRenderAlignmentBounds {
                acoustic_delay_ns: 4_500_000,
                acoustic_uncertainty_ns: 0,
                maximum_anchor_distance_frames: 600,
                maximum_uncertainty_frames: 2,
            },
        )
        .unwrap();
        let outcome = recognition
            .project(
                8,
                alignment.capture_frame,
                &raw,
                Some(AlignedPlayback {
                    playback_stream: 7,
                    capture_stream: 8,
                    alignment: &alignment,
                    samples: &mono,
                }),
                &mut output,
            )
            .unwrap();
        if block < 2 {
            assert_eq!(outcome, RecognitionProjectionOutcome::WarmingUp);
            assert_eq!(output, raw);
        } else {
            assert_eq!(outcome, RecognitionProjectionOutcome::Projected);
            assert_eq!(output, external);
        }
        render.retire_before(end).unwrap();
    }
    assert_eq!(raw, external.map(|sample| sample + 600));
}
