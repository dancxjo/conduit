use super::*;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    HostCallOutcome,
};

#[test]
fn input_is_serialized_and_close_requests_exact_drain() {
    let mut operation = AudioPlayBack {
        work: Some(super::super::audio_stream_budget::AudioStreamBudget::playback_for_test()),
        pending: None,
        next_request: 0,
        drain_marker: ValueRef {
            slot: 9,
            generation: 1,
            byte_len: 1,
        },
        maximum_input_bytes: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
        reply: false,
        observed: false,
        draining: false,
        closed: false,
    };
    let header = conduit_audio::PcmFrameHeader::new(
        conduit_audio::PcmSampleRepresentation::Signed16LittleEndian,
        48000,
        conduit_audio::PcmChannelLayout::StereoLeftRight,
        1,
        1,
        0,
        false,
    )
    .unwrap();
    let mut encoded = header.encode().to_vec();
    encoded.extend_from_slice(&[0; 4]);
    let value = ValueRef {
        slot: 2,
        generation: 1,
        byte_len: encoded.len() as u32,
    };
    let mut io = StepIo::test_frame([Some(value)], [false], [None], None, 8);
    assert_eq!(
        operation.step(&mut io, &StepInputBytes::test_frame([Some(&encoded)], None)),
        StepOutcome::Progress
    );
    assert_eq!(
        io.test_host_request()
            .map(|request| (request.0, request.2.value)),
        Some((RequestId(0), value))
    );
    assert!(io.test_consumed(PortId(0)));
    let mut io = StepIo::test_frame(
        [None],
        [false],
        [None],
        Some((
            RequestId(0),
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
        )),
        8,
    );
    assert_eq!(
        operation.step(&mut io, &StepInputBytes::test_frame([None], None)),
        StepOutcome::Progress
    );
    assert!(io.test_host_completion_consumed());
    let mut io = StepIo::test_frame([None], [true], [None], None, 8);
    assert_eq!(
        operation.step(&mut io, &StepInputBytes::test_frame([None], None)),
        StepOutcome::Progress
    );
    assert_eq!(
        io.test_host_request()
            .map(|request| (request.0, request.2.value)),
        Some((RequestId(1), operation.drain_marker))
    );
    assert!(io.test_consumed_closed(PortId(0)));
}

#[test]
fn continuous_playback_steps_past_finite_limits_and_drains() {
    let mut back = AudioPlayBack {
        work: None,
        pending: None,
        next_request: 0,
        drain_marker: ValueRef {
            slot: 9,
            generation: 1,
            byte_len: 1,
        },
        maximum_input_bytes: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
        reply: false,
        observed: false,
        draining: false,
        closed: false,
    };
    let complete = HostCallOutcome {
        disposition: HostCallDisposition::Completed,
        output: None,
        failure: None,
    };
    for sequence in 0..40_000 {
        let pcm = [0; 240 * 4];
        let header = conduit_audio::PcmFrameHeader::new(
            conduit_audio::PcmSampleRepresentation::Signed16LittleEndian,
            48_000,
            conduit_audio::PcmChannelLayout::StereoLeftRight,
            240,
            1,
            u64::from(sequence) * 240,
            false,
        )
        .unwrap();
        let encoded = header.encode_frame(&pcm).unwrap();
        let value = ValueRef {
            slot: 2,
            generation: sequence + 1,
            byte_len: encoded.len() as u32,
        };
        let mut input = StepIo::test_frame([Some(value)], [false], [None], None, 8);
        assert_eq!(
            back.step(
                &mut input,
                &StepInputBytes::test_frame([Some(&encoded)], None)
            ),
            StepOutcome::Progress
        );
        assert_eq!(
            input.test_host_request().map(|request| request.0),
            Some(RequestId(u32::from(sequence)))
        );
        let mut completion = StepIo::test_frame(
            [None],
            [false],
            [None],
            Some((RequestId(u32::from(sequence)), complete)),
            8,
        );
        assert_eq!(
            back.step(&mut completion, &StepInputBytes::test_frame([None], None)),
            StepOutcome::Progress
        );
    }
    let mut closed = StepIo::test_frame([None], [true], [None], None, 8);
    assert_eq!(
        back.step(&mut closed, &StepInputBytes::test_frame([None], None)),
        StepOutcome::Progress
    );
    assert_eq!(
        closed.test_host_request().map(|request| request.0),
        Some(RequestId(40_000))
    );
    let mut drained = StepIo::test_frame(
        [None],
        [false],
        [None],
        Some((RequestId(40_000), complete)),
        8,
    );
    assert_eq!(
        back.step(&mut drained, &StepInputBytes::test_frame([None], None)),
        StepOutcome::Complete
    );
}
