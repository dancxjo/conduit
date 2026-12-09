use super::*;

fn block(start: u64, frames: u16, clock: u64) -> Vec<u8> {
    let header = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        SOURCE_RATE as u32,
        PcmChannelLayout::Mono,
        frames,
        clock,
        start,
        false,
    )
    .unwrap();
    let payload = (0..frames)
        .flat_map(|index| {
            i16::try_from(start + u64::from(index))
                .unwrap()
                .to_le_bytes()
        })
        .collect::<Vec<_>>();
    header.encode_frame(&payload).unwrap()
}

#[test]
fn rational_mapping_is_contiguous_across_source_blocks() {
    let mut host = PcmProfileConversionHost::new();
    let mut output =
        Vec::with_capacity(conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES as usize);
    host.convert(&block(0, 25, 7), &mut output).unwrap();
    let (first, first_payload) = PcmFrameHeader::decode_frame(&output).unwrap();
    assert_eq!((first.start_frame, first.frame_count), (0, 55));
    assert_eq!(first.sample_rate_hz, 48_000);
    assert_eq!(first.layout, PcmChannelLayout::StereoLeftRight);
    assert!(first_payload
        .as_chunks::<4>()
        .0
        .iter()
        .all(|frame| frame[..2] == frame[2..]));

    host.convert(&block(25, 25, 7), &mut output).unwrap();
    let (second, _) = PcmFrameHeader::decode_frame(&output).unwrap();
    assert_eq!((second.start_frame, second.frame_count), (55, 54));
    assert_eq!(host.source_frames, 50);
    assert_eq!(host.target_frames, 109);
}

#[test]
fn larger_ryan_blocks_keep_converted_samples_and_fit_selected_playback() {
    fn convert(block_frames: u16) -> Vec<u8> {
        let mut host = PcmProfileConversionHost::new();
        let mut output =
            Vec::with_capacity(conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES as usize);
        let mut samples = Vec::new();
        let mut cursor = 0;
        const CLIP_FRAMES: u64 = 503;
        while cursor < CLIP_FRAMES {
            let frames = (CLIP_FRAMES - cursor).min(u64::from(block_frames)) as u16;
            host.convert(&block(cursor, frames, 7), &mut output)
                .unwrap();
            let (header, payload) = PcmFrameHeader::decode_frame(&output).unwrap();
            assert_eq!(header.start_frame(), (samples.len() / 4) as u64);
            assert!(
                output.len() <= conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES as usize
            );
            samples.extend_from_slice(payload);
            cursor += u64::from(frames);
        }
        samples
    }
    assert_eq!(
        convert(conduit_std_offers::AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK),
        convert(25)
    );
}

#[test]
fn malformed_wrong_profile_and_discontinuity_fail_before_state_moves() {
    let mut host = PcmProfileConversionHost::new();
    let mut output = Vec::new();
    assert_eq!(
        host.convert(&[0; 4], &mut output).unwrap_err().code,
        FailureCode::InvalidInput
    );
    let wrong_start = block(1, 4, 7);
    assert_eq!(
        host.convert(&wrong_start, &mut output).unwrap_err().detail,
        11
    );
    assert_eq!((host.source_frames, host.target_frames), (0, 0));
    host.convert(&block(0, 4, 7), &mut output).unwrap();
    assert_eq!(
        host.convert(&block(4, 4, 8), &mut output)
            .unwrap_err()
            .detail,
        11
    );
    assert_eq!(host.source_frames, 4);
}
#[test]
fn long_running_source_extent_overflow_refuses_before_mutation() {
    let mut host = PcmProfileConversionHost::new();
    host.source_frames = u64::MAX;
    let header = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        22_050,
        PcmChannelLayout::Mono,
        1,
        7,
        u64::MAX,
        false,
    )
    .unwrap();
    let encoded = header.encode_frame(&[0, 0]).unwrap();
    let mut output = vec![42];
    assert_eq!(
        host.convert(&encoded, &mut output).unwrap_err().code,
        FailureCode::WorkBudgetExhausted
    );
    assert_eq!(host.source_frames, u64::MAX);
    assert_eq!(host.source_clock, None);
    assert_eq!(output, [42]);
}

#[test]
fn ordered_reply_boundary_passes_without_resetting_the_pcm_clock() {
    let mut host = PcmProfileConversionHost::new();
    let mut output =
        Vec::with_capacity(conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES as usize);
    let capacity = output.capacity();
    let source_frames = conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_SOURCE_FRAMES;
    let mut input = [0; conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES as usize];
    for reply in 0..2 {
        let block = block(reply * u64::from(source_frames), source_frames, 7);
        let frame = PcmReplyEvent::Frame {
            reply,
            encoded: &block,
        };
        let length = frame.encode_into(&mut input).unwrap();
        let start = host.target_frames;
        host.convert_reply_event(&input[..length], &mut output)
            .unwrap();
        let PcmReplyEvent::Frame {
            reply: output_reply,
            encoded,
        } = PcmReplyEvent::decode(&output).unwrap()
        else {
            panic!("expected converted frame");
        };
        assert_eq!(output_reply, reply);
        let header = PcmFrameHeader::decode_frame(encoded).unwrap().0;
        assert!(header.frame_count > conduit_semantic_catalog::AUDIO_PLAY_ALSA_PERIOD_FRAMES);
        assert!(
            header.frame_count <= conduit_semantic_catalog::AUDIO_PLAY_REPLY_ALSA_MAXIMUM_FRAMES
        );
        assert_eq!(
            PcmFrameHeader::decode_frame(encoded).unwrap().0.start_frame,
            start
        );
        let completed = PcmReplyEvent::Completed { reply };
        let length = completed.encode_into(&mut input).unwrap();
        let frames = host.target_frames;
        host.convert_reply_event(&input[..length], &mut output)
            .unwrap();
        assert_eq!(PcmReplyEvent::decode(&output).unwrap(), completed);
        assert_eq!(host.target_frames, frames);
        assert_eq!(output.capacity(), capacity);
    }
}

#[test]
fn standing_conversion_keeps_the_sample_clock_past_finite_lifetime() {
    let mut host = PcmProfileConversionHost::new();
    let mut output =
        Vec::with_capacity(conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES as usize);
    let initial_capacity = output.capacity();
    let samples = [0; 200];
    let mut converted = 0;
    for n in 0..40_000u64 {
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            22_050,
            PcmChannelLayout::Mono,
            100,
            7,
            n * 100,
            false,
        )
        .unwrap();
        host.convert(&header.encode_frame(&samples).unwrap(), &mut output)
            .unwrap();
        let (block, _) = PcmFrameHeader::decode_frame(&output).unwrap();
        assert_eq!(block.start_frame, converted);
        converted += u64::from(block.frame_count);
    }
    assert_eq!(output.capacity(), initial_capacity);
    assert_eq!(converted, (4_000_000 * TARGET_RATE).div_ceil(SOURCE_RATE));
}
