use super::*;

const CAPTURE: u64 = 11;
const PLAYBACK: u64 = 21;
const FRAMES: usize = MAXIMUM_RECOGNITION_PROJECTION_FRAMES;

fn prepared() -> PreparedRecognitionProjection {
    let mut filter = [0; PLAYBACK_FILTER_TAPS];
    filter[PLAYBACK_FILTER_TAPS - 1] = 16384;
    PreparedRecognitionProjection::new(CAPTURE, PLAYBACK, 2, filter).unwrap()
}

fn project(
    state: &mut PreparedRecognitionProjection,
    frame: u64,
    raw: &[i16],
    reference: &[i16],
    output: &mut [i16],
) -> RecognitionProjectionOutcome {
    let alignment = PcmRenderAlignment {
        capture_frame: frame,
        uncertainty_frames: 1,
    };
    state
        .project(
            CAPTURE,
            frame,
            raw,
            Some(AlignedPlayback {
                playback_stream: PLAYBACK,
                capture_stream: CAPTURE,
                alignment: &alignment,
                samples: reference,
            }),
            output,
        )
        .unwrap()
}

#[test]
fn removes_aligned_echo_from_recognition_and_preserves_simultaneous_external_pcm() {
    let mut state = prepared();
    let reference = [1200; FRAMES];
    let external = core::array::from_fn::<_, FRAMES, _>(|i| i as i16 - 80);
    let raw = external.map(|value| value + 600);
    let mut output = [0; FRAMES];
    for frame in [0, FRAMES as u64] {
        assert_eq!(
            project(&mut state, frame, &raw, &reference, &mut output),
            RecognitionProjectionOutcome::WarmingUp
        );
        assert_eq!(output, raw);
    }
    assert_eq!(
        project(&mut state, 2 * FRAMES as u64, &raw, &reference, &mut output),
        RecognitionProjectionOutcome::Projected
    );
    assert_eq!(output, external);
    assert_eq!(raw, external.map(|sample| sample + 600));
}

#[test]
fn missing_reference_and_stream_replacement_pass_raw_and_discard_history() {
    let mut state = prepared();
    let raw = [600; FRAMES];
    let render = [1200; FRAMES];
    let mut output = [0; FRAMES];
    project(&mut state, 0, &raw, &render, &mut output);
    project(&mut state, FRAMES as u64, &raw, &render, &mut output);
    assert_eq!(
        state.project(CAPTURE, 2 * FRAMES as u64, &raw, None, &mut output),
        Ok(RecognitionProjectionOutcome::MissingReference)
    );
    assert_eq!(output, raw);

    let alignment = PcmRenderAlignment {
        capture_frame: 500,
        uncertainty_frames: 1,
    };
    assert_eq!(
        state.project(
            CAPTURE + 1,
            500,
            &raw,
            Some(AlignedPlayback {
                playback_stream: PLAYBACK,
                capture_stream: CAPTURE,
                alignment: &alignment,
                samples: &render,
            }),
            &mut output,
        ),
        Ok(RecognitionProjectionOutcome::WrongStream)
    );
    assert_eq!(output, raw);
    assert_eq!(
        project(&mut state, 500, &raw, &render, &mut output),
        RecognitionProjectionOutcome::WarmingUp
    );
}

#[test]
fn malformed_extent_refuses_before_touching_recognition_output() {
    let mut state = prepared();
    let mut output = [29];
    assert_eq!(
        state.project(CAPTURE, 0, &[1, 2], None, &mut output),
        Err(RecognitionProjectionRefusal::InvalidExtent)
    );
    assert_eq!(output, [29]);
}

#[test]
fn discontinuity_and_uncertainty_are_distinct_without_changing_capture() {
    let mut state = prepared();
    let raw = [600; FRAMES];
    let render = [1200; FRAMES];
    let mut output = [0; FRAMES];
    project(&mut state, 0, &raw, &render, &mut output);
    assert_eq!(
        project(&mut state, 1000, &raw, &render, &mut output),
        RecognitionProjectionOutcome::DiscontinuousCapture
    );
    let alignment = PcmRenderAlignment {
        capture_frame: 1000,
        uncertainty_frames: 3,
    };
    assert_eq!(
        state.project(
            CAPTURE,
            1000,
            &raw,
            Some(AlignedPlayback {
                playback_stream: PLAYBACK,
                capture_stream: CAPTURE,
                alignment: &alignment,
                samples: &render,
            }),
            &mut output,
        ),
        Ok(RecognitionProjectionOutcome::UncertainAlignment)
    );
    assert_eq!(output, raw);
}

#[test]
fn disagreed_prediction_leaves_the_raw_signal_in_recognition() {
    let mut state = prepared();
    let render = [1200; FRAMES];
    let raw = [-250; FRAMES];
    let mut output = [0; FRAMES];
    project(&mut state, 0, &raw, &render, &mut output);
    project(&mut state, FRAMES as u64, &raw, &render, &mut output);
    assert_eq!(
        project(&mut state, 2 * FRAMES as u64, &raw, &render, &mut output),
        RecognitionProjectionOutcome::WeakReference
    );
    assert_eq!(output, raw);
}

#[test]
fn calibrated_prediction_can_only_be_attenuated_when_its_gain_overestimates_echo() {
    let mut state = prepared();
    let render = [1200; FRAMES];
    let raw = [200; FRAMES];
    let mut output = [0; FRAMES];
    project(&mut state, 0, &raw, &render, &mut output);
    project(&mut state, FRAMES as u64, &raw, &render, &mut output);
    assert_eq!(
        project(&mut state, 2 * FRAMES as u64, &raw, &render, &mut output),
        RecognitionProjectionOutcome::Projected
    );
    assert!(output.iter().all(|sample| sample.abs() <= 1));
}

#[test]
fn asymmetric_filter_coefficients_follow_chronological_order() {
    let mut filter = [0; PLAYBACK_FILTER_TAPS];
    filter[PLAYBACK_FILTER_TAPS - 2] = 16384; // One sample behind, gain 1/2.
    filter[PLAYBACK_FILTER_TAPS - 4] = -8192; // Three samples behind, gain -1/4.
    let mut state = PreparedRecognitionProjection::new(CAPTURE, PLAYBACK, 2, filter).unwrap();
    let rendered = core::array::from_fn::<_, FRAMES, _>(|i| 4 * (i as i16 - 80));
    let external = core::array::from_fn::<_, FRAMES, _>(|i| (i % 5) as i16 - 2);
    let observed = core::array::from_fn::<_, FRAMES, _>(|i| {
        rendered[(i + FRAMES - 1) % FRAMES] / 2 - rendered[(i + FRAMES - 3) % FRAMES] / 4
            + external[i]
    });
    let mut output = [0; FRAMES];
    project(&mut state, 0, &observed, &rendered, &mut output);
    project(&mut state, FRAMES as u64, &observed, &rendered, &mut output);
    assert_eq!(
        project(
            &mut state,
            (2 * FRAMES) as u64,
            &observed,
            &rendered,
            &mut output
        ),
        RecognitionProjectionOutcome::Projected
    );
    assert_eq!(output, external);
}

#[test]
fn phase_correction_stays_inside_the_admitted_alignment_uncertainty() {
    let mut state = prepared();
    let render = core::array::from_fn::<_, FRAMES, _>(|i| 2 * ((i * i * 17 % 1021) as i16 - 510));
    let raw = core::array::from_fn::<_, FRAMES, _>(|i| render[(i + FRAMES - 1) % FRAMES] / 2);
    let mut output = [0; FRAMES];
    for frame in [0, FRAMES as u64] {
        project(&mut state, frame, &raw, &render, &mut output);
    }
    assert_eq!(
        project(&mut state, 2 * FRAMES as u64, &raw, &render, &mut output),
        RecognitionProjectionOutcome::PhaseCorrected { delay_frames: 1 }
    );
    assert_eq!(output[0], raw[0]);
    assert!(output[1..].iter().all(|sample| *sample == 0));

    let alignment = PcmRenderAlignment {
        capture_frame: 3 * FRAMES as u64,
        uncertainty_frames: 0,
    };
    assert_eq!(
        state.project(
            CAPTURE,
            alignment.capture_frame,
            &raw,
            Some(AlignedPlayback {
                playback_stream: PLAYBACK,
                capture_stream: CAPTURE,
                alignment: &alignment,
                samples: &render,
            }),
            &mut output,
        ),
        Ok(RecognitionProjectionOutcome::WeakReference)
    );
    assert_eq!(output, raw);
}
