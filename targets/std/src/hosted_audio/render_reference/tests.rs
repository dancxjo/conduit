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
