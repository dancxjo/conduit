//! Fenced integration of independent capture with exact aligned references.

use super::{MAX_BLOCK, PlaybackReference, Refusal, TAPS};

pub(super) struct AlignedRender<'a> {
    pub(super) stream: u64,
    pub(super) capture_frame: u64,
    pub(super) samples: &'a [i16],
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ReferenceUse {
    Applied,
    Missing,
    WrongStream,
    WrongRange,
    Discontinuous,
}

pub(super) struct CaptureProjection {
    playback_stream: u64,
    filter: PlaybackReference,
}

impl CaptureProjection {
    pub(super) fn new(playback_stream: u64, coefficients: [i16; TAPS]) -> Self {
        Self {
            playback_stream,
            filter: PlaybackReference::new(coefficients),
        }
    }

    fn replace_stream(&mut self, stream: u64, coefficients: [i16; TAPS]) {
        *self = Self::new(stream, coefficients);
    }

    // The caller keeps capture as an independent observation. The destination
    // is a derived recognition input even when it equals the original bytes.
    pub(super) fn project(
        &mut self,
        capture_frame: u64,
        capture: &[i16],
        render: Option<AlignedRender<'_>>,
        recognition: &mut [i16],
    ) -> Result<ReferenceUse, Refusal> {
        if capture.is_empty() || capture.len() != recognition.len() {
            return Err(Refusal::ExtentMismatch);
        }
        if capture.len() > MAX_BLOCK {
            return Err(Refusal::ExtentTooLarge);
        }
        capture_frame
            .checked_add(capture.len() as u64)
            .ok_or(Refusal::FrameOverflow)?;

        let disposition = match render {
            None => ReferenceUse::Missing,
            Some(render) if render.stream == 0 || render.stream != self.playback_stream => {
                ReferenceUse::WrongStream
            }
            Some(render)
                if render.capture_frame != capture_frame
                    || render.samples.len() != capture.len() =>
            {
                ReferenceUse::WrongRange
            }
            Some(render) => {
                match self
                    .filter
                    .project(capture_frame, render.samples, capture, recognition)
                {
                    Ok(()) => return Ok(ReferenceUse::Applied),
                    Err(Refusal::Discontinuous { .. }) => ReferenceUse::Discontinuous,
                    Err(error) => return Err(error),
                }
            }
        };
        self.filter.reset();
        recognition.copy_from_slice(capture);
        Ok(disposition)
    }
}

#[test]
fn absent_reference_preserves_the_observation_and_clears_previous_playback() {
    let mut coefficients = [0; TAPS];
    coefficients[TAPS - 2] = 16384;
    let mut projection = CaptureProjection::new(5, coefficients);
    let capture = [17];
    let mut recognized = [0];
    assert_eq!(
        projection.project(
            0,
            &capture,
            Some(AlignedRender {
                stream: 5,
                capture_frame: 0,
                samples: &[200]
            }),
            &mut recognized
        ),
        Ok(ReferenceUse::Applied)
    );
    assert_eq!(
        projection.project(1, &capture, None, &mut recognized),
        Ok(ReferenceUse::Missing)
    );
    assert_eq!(recognized, capture);
    assert_eq!(
        projection.project(
            2,
            &capture,
            Some(AlignedRender {
                stream: 5,
                capture_frame: 2,
                samples: &[0]
            }),
            &mut recognized
        ),
        Ok(ReferenceUse::Applied)
    );
    assert_eq!(recognized, capture);
}

#[test]
fn different_stream_and_wrong_ranges_do_not_modify_recognition_samples() {
    let mut coefficients = [0; TAPS];
    coefficients[TAPS - 1] = 16384;
    let mut projection = CaptureProjection::new(5, coefficients);
    projection.replace_stream(6, coefficients);
    let capture = [117];
    let mut recognized = [0];
    for (stream, capture_frame, expected) in [
        (5, 10, ReferenceUse::WrongStream),
        (6, 11, ReferenceUse::WrongRange),
        (6, 10, ReferenceUse::Applied),
    ] {
        let render = AlignedRender {
            stream,
            capture_frame,
            samples: &[200],
        };
        let applied = expected == ReferenceUse::Applied;
        assert_eq!(
            projection.project(10, &capture, Some(render), &mut recognized),
            Ok(expected)
        );
        assert_eq!(capture, [117]);
        assert_eq!(recognized, if applied { [17] } else { capture });
    }
}

#[test]
fn discontinuity_is_visible_and_passes_capture_through() {
    let mut coefficients = [0; TAPS];
    coefficients[TAPS - 1] = 16384;
    let mut projection = CaptureProjection::new(5, coefficients);
    let capture = [117];
    let mut recognized = [0];
    for (capture_frame, expected) in [(7, ReferenceUse::Applied), (9, ReferenceUse::Discontinuous)]
    {
        let render = AlignedRender {
            stream: 5,
            capture_frame,
            samples: &[200],
        };
        let applied = expected == ReferenceUse::Applied;
        assert_eq!(
            projection.project(capture_frame, &capture, Some(render), &mut recognized),
            Ok(expected)
        );
        assert_eq!(recognized, if applied { [17] } else { capture });
    }
}
