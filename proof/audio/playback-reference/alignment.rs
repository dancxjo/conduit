//! Fenced mapping from paired PCM observations onto one capture frame grid.

const NANOS_PER_SECOND: i128 = 1_000_000_000;

#[derive(Clone, Copy)]
pub(super) struct FrameObservation {
    // The observation source must supply the same Host Boot and clock identity.
    pub(super) clock: u64,
    pub(super) frame: u64,
    pub(super) time_ns: u64,
    pub(super) uncertainty_ns: u64,
    pub(super) rate_hz: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum AlignmentRefusal {
    WrongClock,
    WrongRate,
    OutsideCaptureGrid,
    Uncertain { frames: u64 },
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Alignment {
    pub(super) capture_frame: u64,
    pub(super) uncertainty_frames: u64,
}

pub(super) fn align_render_frame(
    playback: FrameObservation,
    capture: FrameObservation,
    render_frame: u64,
    room_delay_ns: u64,
    room_uncertainty_ns: u64,
    maximum_uncertainty_frames: u64,
) -> Result<Alignment, AlignmentRefusal> {
    if playback.clock == 0 || playback.clock != capture.clock {
        return Err(AlignmentRefusal::WrongClock);
    }
    if playback.rate_hz == 0 || playback.rate_hz != capture.rate_hz {
        return Err(AlignmentRefusal::WrongRate);
    }
    let rate = i128::from(capture.rate_hz);
    let time_delta_ns =
        i128::from(playback.time_ns) - i128::from(capture.time_ns) + i128::from(room_delay_ns);
    let frames_numerator = (i128::from(capture.frame) + i128::from(render_frame)
        - i128::from(playback.frame))
        * NANOS_PER_SECOND
        + time_delta_ns * rate;
    let rounded_frame = (frames_numerator + NANOS_PER_SECOND / 2).div_euclid(NANOS_PER_SECOND);
    let capture_frame =
        u64::try_from(rounded_frame).map_err(|_| AlignmentRefusal::OutsideCaptureGrid)?;
    let rounding_error = (frames_numerator - rounded_frame * NANOS_PER_SECOND).abs();
    let total_uncertainty = rounding_error
        + (i128::from(capture.uncertainty_ns)
            + i128::from(playback.uncertainty_ns)
            + i128::from(room_uncertainty_ns))
            * rate;
    let frames = (total_uncertainty + NANOS_PER_SECOND - 1) / NANOS_PER_SECOND;
    let uncertainty_frames =
        u64::try_from(frames).map_err(|_| AlignmentRefusal::OutsideCaptureGrid)?;
    if uncertainty_frames > maximum_uncertainty_frames {
        return Err(AlignmentRefusal::Uncertain {
            frames: uncertainty_frames,
        });
    }
    Ok(Alignment {
        capture_frame,
        uncertainty_frames,
    })
}

fn observation(frame: u64, time_ns: u64) -> FrameObservation {
    FrameObservation {
        clock: 1,
        frame,
        time_ns,
        uncertainty_ns: 0,
        rate_hz: 48_000,
    }
}

#[test]
fn mapping_uses_render_coordinates_and_measured_room_delay() {
    let playback = observation(960, 1_020_000_000);
    let capture = observation(0, 1_000_000_000);
    assert_eq!(
        align_render_frame(playback, capture, 1440, 4_500_000, 0, 0),
        Ok(Alignment {
            capture_frame: 1656,
            uncertainty_frames: 0,
        })
    );
}

#[test]
fn uncertainty_includes_both_anchors_room_and_frame_rounding() {
    let playback = FrameObservation {
        uncertainty_ns: 35_000,
        ..observation(0, 1_000_001_000)
    };
    let capture = FrameObservation {
        uncertainty_ns: 20_000,
        ..observation(0, 1_000_000_000)
    };
    assert_eq!(
        align_render_frame(playback, capture, 0, 0, 5_000, 3),
        Ok(Alignment {
            capture_frame: 0,
            uncertainty_frames: 3,
        })
    );
    assert_eq!(
        align_render_frame(playback, capture, 0, 0, 5_000, 2),
        Err(AlignmentRefusal::Uncertain { frames: 3 })
    );
}

#[test]
fn mapping_refuses_different_clock_and_rate_and_unrepresentable_frame() {
    let capture = observation(0, 1_000_000_000);
    assert_eq!(
        align_render_frame(
            FrameObservation {
                clock: 2,
                ..capture
            },
            capture,
            0,
            0,
            0,
            0
        ),
        Err(AlignmentRefusal::WrongClock)
    );
    assert_eq!(
        align_render_frame(
            FrameObservation {
                rate_hz: 16_000,
                ..capture
            },
            capture,
            0,
            0,
            0,
            0
        ),
        Err(AlignmentRefusal::WrongRate)
    );
    assert_eq!(
        align_render_frame(observation(0, 0), capture, 0, 0, 0, 0),
        Err(AlignmentRefusal::OutsideCaptureGrid)
    );
    assert_eq!(
        align_render_frame(
            observation(0, u64::MAX),
            observation(u64::MAX, 0),
            u64::MAX,
            u64::MAX,
            0,
            0
        ),
        Err(AlignmentRefusal::OutsideCaptureGrid)
    );
}
