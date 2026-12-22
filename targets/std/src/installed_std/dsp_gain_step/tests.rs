use super::*;
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use conduit_semantic_catalog::{prepare_dsp_source_package, AUDIO_RENDER_BLOCK_FRAMES};

fn source(rate: u32) -> Vec<u8> {
    let samples = [i16::MIN, -20_000, -3, -1, 0, 1, 3, 20_000, i16::MAX];
    let payload: Vec<_> = samples
        .into_iter()
        .cycle()
        .take(usize::from(AUDIO_RENDER_BLOCK_FRAMES) * 2)
        .flat_map(i16::to_le_bytes)
        .collect();
    PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        rate,
        PcmChannelLayout::StereoLeftRight,
        AUDIO_RENDER_BLOCK_FRAMES,
        713,
        960,
        true,
    )
    .unwrap()
    .encode_frame(&payload)
    .unwrap()
}

#[test]
fn checked_gain_preserves_header_and_matches_q8_reference_in_both_channels() {
    let package = prepare_dsp_source_package().unwrap();
    let source = source(48_000);
    let (header, original) = PcmFrameHeader::decode_frame(&source).unwrap();
    for gain in [0, 128, 256, 512, 4096] {
        let mut operation = PreparedDspGainBlock::prepare(&package, gain).unwrap();
        let mut output = [0; DSP_DEMAND_PCM_BYTES as usize];
        operation.apply(&source, &mut output).unwrap();
        let (actual_header, actual) = PcmFrameHeader::decode_frame(&output).unwrap();
        assert_eq!(actual_header.encode(), header.encode());
        for (input, output) in original.chunks_exact(2).zip(actual.chunks_exact(2)) {
            let input = i32::from(i16::from_le_bytes(input.try_into().unwrap()));
            let expected = (input * gain as i32 / 256).clamp(-32_767, 32_767) as i16;
            assert_eq!(i16::from_le_bytes(output.try_into().unwrap()), expected);
        }
    }
    assert!(PreparedDspGainBlock::prepare(&package, 4097).is_err());
}

#[test]
fn gain_waits_for_byte_capacity_reoffers_until_commit_and_cancels() {
    let mut back = DspGainBack::new(
        PreparedDspGainBlock::prepare(&prepare_dsp_source_package().unwrap(), 128).unwrap(),
    );
    let source = source(48_000);
    let reference = ValueRef {
        slot: 17,
        generation: 1,
        byte_len: DSP_DEMAND_PCM_BYTES,
    };
    let mut blocked = StepIo::test_frame(
        [Some(reference)],
        [false],
        [Some(DSP_DEMAND_PCM_BYTES - 1)],
        None,
        1,
    );
    let inputs = StepInputBytes::test_frame([Some(&source)], None);
    assert_eq!(back.step(&mut blocked, &inputs), StepOutcome::Await);
    assert!(!blocked.test_consumed(PORT));
    assert!(StepBack::<1>::prepared_output(&back, PORT).is_none());

    let ready = || {
        StepIo::test_frame(
            [Some(reference)],
            [false],
            [Some(DSP_DEMAND_PCM_BYTES)],
            None,
            1,
        )
    };
    let mut first = ready();
    assert_eq!(back.step(&mut first, &inputs), StepOutcome::Progress);
    assert!(first.test_consumed(PORT));
    assert_eq!(
        first.test_prepared_output(),
        Some((PORT, DSP_DEMAND_PCM_BYTES))
    );
    let expected = StepBack::<1>::prepared_output(&back, PORT)
        .unwrap()
        .to_vec();

    let mut retry = ready();
    assert_eq!(back.step(&mut retry, &inputs), StepOutcome::Progress);
    assert_eq!(
        StepBack::<1>::prepared_output(&back, PORT),
        Some(expected.as_slice())
    );
    StepBack::<1>::step_committed(&mut back);
    assert!(StepBack::<1>::prepared_output(&back, PORT).is_none());

    let mut closed = StepIo::test_frame([None], [true], [None], None, 1);
    assert_eq!(
        back.step(&mut closed, &StepInputBytes::test_frame([None], None)),
        StepOutcome::Complete,
    );
    assert!(closed.test_consumed_closed(PORT));

    let mut staged = ready();
    assert_eq!(back.step(&mut staged, &inputs), StepOutcome::Progress);
    StepBack::<1>::cancel(&mut back);
    assert!(StepBack::<1>::prepared_output(&back, PORT).is_none());
    let mut after_cancel = ready();
    assert_eq!(back.step(&mut after_cancel, &inputs), StepOutcome::Complete);
    assert!(!after_cancel.test_consumed(PORT));
}

#[test]
fn wrong_sample_rate_refuses_even_when_wire_length_matches() {
    let mut back = DspGainBack::new(
        PreparedDspGainBlock::prepare(&prepare_dsp_source_package().unwrap(), 256).unwrap(),
    );
    let source = source(44_100);
    let mut io = StepIo::test_frame(
        [Some(ValueRef {
            slot: 3,
            generation: 1,
            byte_len: DSP_DEMAND_PCM_BYTES,
        })],
        [false],
        [Some(DSP_DEMAND_PCM_BYTES)],
        None,
        1,
    );
    assert!(matches!(
        back.step(&mut io, &StepInputBytes::test_frame([Some(&source)], None)),
        StepOutcome::Fail(Failure {
            code: FailureCode::InvalidInput,
            ..
        })
    ));
    assert!(!io.test_consumed(PORT));
    assert!(StepBack::<1>::prepared_output(&back, PORT).is_none());
}
