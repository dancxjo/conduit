use super::*;
use conduit_kernel::{
    HostCallOutcome,
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
};

#[test]
fn input_is_serialized_and_close_requests_exact_drain() {
    let mut operation = AudioPlayBack {
        observed: false,
        maximum_input: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
        work: super::super::audio_stream_budget::AudioStreamBudget::playback_for_test(),
        pending: None,
        next_request: 0,
        drain_marker: ValueRef {
            slot: 9,
            generation: 1,
            byte_len: 1,
        },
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

    // The upstream Cord can accept another block while the physical write is pending.
    let mut waiting = StepIo::test_frame([Some(value)], [false], [None], None, 8);
    assert_eq!(
        operation.step(
            &mut waiting,
            &StepInputBytes::test_frame([Some(&encoded)], None),
        ),
        StepOutcome::Await
    );
    assert!(!waiting.test_consumed(PortId(0)));
    assert!(waiting.test_host_request().is_none());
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
