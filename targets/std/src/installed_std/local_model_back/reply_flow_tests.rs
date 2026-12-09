//! Reply framing across two requests on the same open model Flow.
use super::*;
use conduit_ai::{encode_generated_text_chunk, GeneratedReplyEvent, GeneratedTextChunk};
use conduit_kernel::{HostCallOutcome, ValueRef};

#[test]
fn reply_boundaries_wait_for_capacity_and_leave_the_model_flow_open() {
    let mut back = LocalModelBack {
        maximum_input_bytes: 64,
        pending: None,
        next_request: 0,
        closed: false,
        flow: false,
        emitted: false,
        stream: true,
        stream_complete: false,
        reply_output: Some(ReplyOutput::prepare()),
        input: None,
    };
    let empty = StepInputBytes::test_frame([None], None);
    let chunk = GeneratedTextChunk::new(0, "The creek is quiet.".into()).unwrap();
    let encoded = encode_generated_text_chunk(&chunk).unwrap();
    let input = ValueRef {
        slot: 1,
        generation: 1,
        byte_len: 12,
    };
    let chunk_value = ValueRef {
        slot: 2,
        generation: 1,
        byte_len: encoded.len() as u32,
    };
    for reply in 0..2 {
        let mut io = StepIo::test_frame([Some(input)], [false], [Some(128)], None, 16);
        assert_eq!(back.step(&mut io, &empty), StepOutcome::Progress);
        let request = io.test_host_request().unwrap().0;
        let completion = HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: Some(BoundedValueRef::new(chunk_value, 128).unwrap()),
            failure: None,
        };
        let host_output = StepInputBytes::test_frame([None], Some(&encoded));
        let mut blocked =
            StepIo::test_frame([None], [false], [Some(1)], Some((request, completion)), 16);
        assert_eq!(back.step(&mut blocked, &host_output), StepOutcome::Await);
        assert!(!blocked.test_host_completion_consumed());

        let mut io = StepIo::test_frame(
            [None],
            [false],
            [Some(128)],
            Some((request, completion)),
            16,
        );
        assert_eq!(back.step(&mut io, &host_output), StepOutcome::Progress);
        let event = StepBack::<1>::prepared_output(&back, PortId(0)).unwrap();
        assert_eq!(
            GeneratedReplyEvent::decode(event).unwrap(),
            GeneratedReplyEvent::Delta {
                reply,
                chunk: chunk.clone()
            },
        );
        StepBack::<1>::step_committed(&mut back);

        let request = io.test_host_request().unwrap().0;
        let completion = HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: None,
            failure: None,
        };
        let mut blocked =
            StepIo::test_frame([None], [false], [Some(1)], Some((request, completion)), 16);
        assert_eq!(back.step(&mut blocked, &empty), StepOutcome::Await);
        assert!(!blocked.test_host_completion_consumed());
        let mut io = StepIo::test_frame(
            [None],
            [false],
            [Some(128)],
            Some((request, completion)),
            16,
        );
        assert_eq!(back.step(&mut io, &empty), StepOutcome::Progress);
        let event = StepBack::<1>::prepared_output(&back, PortId(0)).unwrap();
        assert_eq!(
            GeneratedReplyEvent::decode(event).unwrap(),
            GeneratedReplyEvent::Completed { reply },
        );
        StepBack::<1>::step_committed(&mut back);
        assert!(io.test_host_request().is_none());
        assert!(!StepBack::<1>::retains_host_call_input(
            &back, request, input
        ));
    }
    let mut io = StepIo::test_frame([None], [true], [Some(128)], None, 16);
    assert_eq!(back.step(&mut io, &empty), StepOutcome::Complete);
}
