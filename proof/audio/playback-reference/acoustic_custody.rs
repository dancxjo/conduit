//! Fenced composition proof for qualified playback, capture and recognition.

use super::TAPS;
use super::alignment::{AlignmentRefusal, FrameObservation, align_render_frame};
use super::capture_projection::{AlignedRender, CaptureProjection, ReferenceUse};
use super::write_custody::{AcceptedRender, Refusal as RenderRefusal};

const STREAM: u64 = 5;
const RENDER: [i16; 4] = [100, -200, 300, -400];
const ECHO: [i16; 4] = [50, -100, 150, -200];

fn projection() -> CaptureProjection {
    let mut coefficients = [0; TAPS];
    coefficients[TAPS - 1] = 16384;
    CaptureProjection::new(STREAM, coefficients)
}

#[derive(Debug, PartialEq, Eq)]
enum Evidence {
    Projection(ReferenceUse),
    AlignmentRefused(AlignmentRefusal),
}

fn reference(
    render: &mut AcceptedRender,
    playback_clock: FrameObservation,
    capture_clock: FrameObservation,
    capture_frame: u64,
    capture: &[i16],
    output: &mut [i16],
    projection: &mut CaptureProjection,
) -> Evidence {
    let block = render.take_completed();
    let aligned = block
        .as_ref()
        .map(|block| {
            let alignment =
                align_render_frame(playback_clock, capture_clock, block.start, 4_500_000, 0, 0)?;
            Ok(AlignedRender {
                stream: block.stream,
                capture_frame: alignment.capture_frame,
                samples: &block.samples[..block.len],
            })
        })
        .transpose();
    match aligned {
        Ok(reference) => Evidence::Projection(
            projection
                .project(capture_frame, capture, reference, output)
                .unwrap(),
        ),
        Err(reason) => {
            projection
                .project(capture_frame, capture, None, output)
                .unwrap();
            Evidence::AlignmentRefused(reason)
        }
    }
}

fn clocks() -> (FrameObservation, FrameObservation) {
    let playback = FrameObservation {
        clock: 9,
        frame: 0,
        time_ns: 1_000_000_000,
        uncertainty_ns: 0,
        rate_hz: 16_000,
    };
    let capture = FrameObservation {
        frame: 100,
        ..playback
    };
    (playback, capture)
}

fn accepted() -> AcceptedRender {
    let mut render = AcceptedRender::for_stream(STREAM);
    render
        .reserve(STREAM, 0, &RENDER)
        .unwrap()
        .complete(RENDER.len())
        .unwrap();
    render
}

#[test]
fn acknowledged_echo_is_removed_from_recognition_and_remains_in_capture() {
    let (playback, capture) = clocks();
    let mut render = accepted();
    let mut projection = projection();
    let mut output = [0; 4];

    assert_eq!(
        reference(
            &mut render,
            playback,
            capture,
            172,
            &ECHO,
            &mut output,
            &mut projection
        ),
        Evidence::Projection(ReferenceUse::Missing)
    );
    assert_eq!(output, ECHO);

    render.observe_device_cursor(STREAM, 4).unwrap();
    assert_eq!(
        reference(
            &mut render,
            playback,
            capture,
            172,
            &ECHO,
            &mut output,
            &mut projection
        ),
        Evidence::Projection(ReferenceUse::Applied)
    );
    assert_eq!(output, [0; 4]);
    assert_eq!(ECHO, [50, -100, 150, -200]);
}

#[test]
fn simultaneous_external_signal_survives_and_later_identical_words_need_no_reference() {
    let (playback, capture) = clocks();
    let mut render = accepted();
    render.observe_device_cursor(STREAM, 4).unwrap();
    let mut projection = projection();
    let external = [10, 20, -30, 40];
    let mixed = std::array::from_fn::<_, 4, _>(|i| ECHO[i] + external[i]);
    let mut output = [0; 4];
    assert_eq!(
        reference(
            &mut render,
            playback,
            capture,
            172,
            &mixed,
            &mut output,
            &mut projection
        ),
        Evidence::Projection(ReferenceUse::Applied)
    );
    assert_eq!(output, external);
    assert_eq!(mixed, [60, -80, 120, -160]);

    // The same waveform later has independent capture custody.
    assert_eq!(
        reference(
            &mut render,
            playback,
            capture,
            4000,
            &ECHO,
            &mut output,
            &mut projection
        ),
        Evidence::Projection(ReferenceUse::Missing)
    );
    assert_eq!(output, ECHO);
}

#[test]
fn stream_loss_and_clock_mismatch_cannot_claim_a_capture_as_playback() {
    let (playback, capture) = clocks();
    let mut render = accepted();
    render.observe_device_cursor(STREAM, 4).unwrap();
    let mut projection = projection();
    let mut output = [0; 4];
    let other_clock = FrameObservation {
        clock: 10,
        ..capture
    };
    assert_eq!(
        reference(
            &mut render,
            playback,
            other_clock,
            172,
            &ECHO,
            &mut output,
            &mut projection
        ),
        Evidence::AlignmentRefused(AlignmentRefusal::WrongClock)
    );
    assert_eq!(output, ECHO);

    let mut render = accepted();
    render.lose_stream(STREAM).unwrap();
    assert_eq!(
        render.observe_device_cursor(STREAM, 4),
        Err(RenderRefusal::StreamLost)
    );
    assert_eq!(
        reference(
            &mut render,
            playback,
            capture,
            172,
            &ECHO,
            &mut output,
            &mut projection
        ),
        Evidence::Projection(ReferenceUse::Missing)
    );
    assert_eq!(output, ECHO);
}
