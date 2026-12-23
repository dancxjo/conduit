use conduit_audio::PcmFrameHeader;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    FailureCode, PortId, ValueRef,
};
use conduit_semantic_catalog::PCM16_BLOCK_MAXIMUM_BYTES;
use conduit_std_host::flow_activation::PreparedPcm16BlockBack as Back;

fn frame(sample: Option<&[u8]>, ready: bool, closed: bool) -> (StepIo<1>, StepInputBytes<'_, 1>) {
    (
        StepIo::test_frame(
            [sample.map(|bytes| ValueRef {
                slot: 0,
                generation: 1,
                byte_len: bytes.len() as u32,
            })],
            [closed],
            [ready.then_some(PCM16_BLOCK_MAXIMUM_BYTES)],
            None,
            8,
        ),
        StepInputBytes::test_frame([sample], None),
    )
}

#[test]
fn full_block_retries_and_partial_close_commit_only_once() {
    let mut back = Back::prepare(2, 17, 120, 3).unwrap();
    let first = 24_i32.to_le_bytes();
    let second = (-27_i32).to_le_bytes();
    let third = 52_i32.to_le_bytes();
    let (mut io, bytes) = frame(Some(&first), false, false);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
    assert!(io.test_consumed(PortId(0)));
    <Back as StepBack<1>>::step_committed(&mut back);
    let (mut io, bytes) = frame(Some(&second), false, false);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Await);
    assert!(!io.test_consumed(PortId(0)));
    for _ in 0..2 {
        let (mut io, bytes) = frame(Some(&second), true, false);
        assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
        let encoded = <Back as StepBack<1>>::prepared_output(&back, PortId(0)).unwrap();
        let (header, pcm) = PcmFrameHeader::decode_frame(encoded).unwrap();
        assert_eq!(header.start_frame(), 120);
        assert_eq!(header.frame_count(), 2);
        assert_eq!(pcm, &[24, 0, 229, 255]);
    }
    <Back as StepBack<1>>::step_committed(&mut back);
    let (mut io, bytes) = frame(Some(&third), false, false);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
    <Back as StepBack<1>>::step_committed(&mut back);
    let (mut io, bytes) = frame(Some(&third), true, false);
    assert!(
        matches!(back.step(&mut io, &bytes), StepOutcome::Fail(failure)
        if failure.code == FailureCode::WorkBudgetExhausted)
    );
    let (mut io, bytes) = frame(None, false, true);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Await);
    let (mut io, bytes) = frame(None, true, true);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
    let encoded = <Back as StepBack<1>>::prepared_output(&back, PortId(0)).unwrap();
    let (header, pcm) = PcmFrameHeader::decode_frame(encoded).unwrap();
    assert_eq!(header.start_frame(), 122);
    assert_eq!(header.frame_count(), 1);
    assert_eq!(pcm, 52_i16.to_le_bytes());
    <Back as StepBack<1>>::step_committed(&mut back);
    let (mut io, bytes) = frame(None, true, false);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Complete);
}

#[test]
fn invalid_codes_do_not_consume_input_and_cancel_discards_the_tail() {
    assert!(Back::prepare(2, 0, 0, 3).is_err());
    assert!(Back::prepare(2, 1, u64::MAX, 3).is_err());
    let mut back = Back::prepare(2, 17, 120, 3).unwrap();
    let invalid = 32768_i32.to_le_bytes();
    let good = 23_i32.to_le_bytes();
    let (mut io, bytes) = frame(Some(&invalid), true, false);
    assert!(
        matches!(back.step(&mut io, &bytes), StepOutcome::Fail(failure)
        if failure.code == FailureCode::InvalidInput)
    );
    assert!(!io.test_consumed(PortId(0)));
    let (mut io, bytes) = frame(Some(&good), true, false);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
    <Back as StepBack<1>>::step_committed(&mut back);
    <Back as StepBack<1>>::cancel(&mut back);
    assert!(<Back as StepBack<1>>::prepared_output(&back, PortId(0)).is_none());
    let (mut io, bytes) = frame(None, true, true);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Complete);
}
