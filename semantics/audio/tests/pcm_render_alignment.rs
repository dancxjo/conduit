use conduit_audio::{
    align_pcm_render_frame, PcmPositionObservation, PcmRenderAlignment, PcmRenderAlignmentBounds,
    PcmRenderAlignmentRefusal,
};
use conduit_core::{BootId, HostId, MonotonicClockIdentity, MonotonicInstant, TemporalScale};

fn instant(boot: &str, timestamp: u64) -> MonotonicInstant {
    MonotonicInstant::new(
        timestamp,
        MonotonicClockIdentity::new(
            HostId::from("host/speaker-and-microphone"),
            BootId::from(boot),
            "clock/monotonic".into(),
            TemporalScale::Nanoseconds,
            1,
            0,
        )
        .unwrap(),
    )
    .unwrap()
}

fn position(
    stream_clock: u64,
    frame: u64,
    instant: &MonotonicInstant,
) -> PcmPositionObservation<'_> {
    PcmPositionObservation {
        stream_clock,
        frame,
        instant,
        sample_rate_hz: 48_000,
        uncertainty_ns: 0,
    }
}

fn bounds() -> PcmRenderAlignmentBounds {
    PcmRenderAlignmentBounds {
        acoustic_delay_ns: 4_500_000,
        acoustic_uncertainty_ns: 5_000,
        maximum_anchor_distance_frames: 2400,
        maximum_uncertainty_frames: 1,
    }
}

#[test]
fn maps_an_observed_render_frame_onto_the_independent_capture_grid() {
    let playback_clock = instant("boot/current", 1_020_000_000);
    let capture_clock = instant("boot/current", 1_000_000_000);
    assert_eq!(
        align_pcm_render_frame(
            position(5, 960, &playback_clock),
            position(8, 0, &capture_clock),
            (5, 8),
            1440,
            bounds()
        ),
        Ok(PcmRenderAlignment {
            capture_frame: 1656,
            uncertainty_frames: 1
        })
    );
}

#[test]
fn refuses_stale_boot_and_replaced_device_stream_independently() {
    let current_clock = instant("boot/current", 1_000_000_000);
    let old_clock = instant("boot/old", 1_000_000_000);
    assert_eq!(
        align_pcm_render_frame(
            position(5, 0, &old_clock),
            position(8, 0, &current_clock),
            (5, 8),
            0,
            bounds()
        ),
        Err(PcmRenderAlignmentRefusal::WrongClock)
    );
    assert_eq!(
        align_pcm_render_frame(
            position(5, 0, &current_clock),
            position(8, 0, &current_clock),
            (5, 9),
            0,
            bounds()
        ),
        Err(PcmRenderAlignmentRefusal::WrongStream)
    );
}

#[test]
fn reports_window_and_uncertainty_failures_separately() {
    let clock = instant("boot/current", 1_000_000_000);
    let capture = position(8, 0, &clock);
    let playback = PcmPositionObservation {
        uncertainty_ns: 60_000,
        ..position(5, 0, &clock)
    };
    assert_eq!(
        align_pcm_render_frame(playback, capture, (5, 8), 2401, bounds()),
        Err(PcmRenderAlignmentRefusal::OutsideObservationWindow)
    );
    assert_eq!(
        align_pcm_render_frame(playback, capture, (5, 8), 0, bounds()),
        Err(PcmRenderAlignmentRefusal::Uncertain { frames: 4 })
    );
}

#[test]
fn maps_native_48_khz_playback_to_native_16_khz_capture_without_rounding_twice() {
    let clock = instant("boot/current", 1_000_000_000);
    let playback = position(5, 0, &clock);
    let capture = PcmPositionObservation {
        sample_rate_hz: 16_000,
        ..position(8, 100, &clock)
    };
    let wider_uncertainty = PcmRenderAlignmentBounds {
        maximum_uncertainty_frames: 2,
        ..bounds()
    };
    assert_eq!(
        align_pcm_render_frame(playback, capture, (5, 8), 480, wider_uncertainty),
        Ok(PcmRenderAlignment {
            capture_frame: 332,
            uncertainty_frames: 1
        })
    );
}
