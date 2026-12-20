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
    let mut host = PcmProfileConversionHost::new(None);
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
fn period_sized_handoffs_preserve_the_same_pcm_as_small_blocks() {
    fn converted(partition: &[u16]) -> Vec<u8> {
        let mut host = PcmProfileConversionHost::new(None);
        let mut output = Vec::new();
        let mut pcm = Vec::new();
        let mut start = 0;
        for &frames in partition {
            host.convert(&block(start, frames, 7), &mut output).unwrap();
            let (header, payload) = PcmFrameHeader::decode_frame(&output).unwrap();
            assert_eq!(header.start_frame, (pcm.len() / 4) as u64);
            assert!(header.frame_count <= conduit_semantic_catalog::AUDIO_PLAY_ALSA_PERIOD_FRAMES);
            pcm.extend_from_slice(payload);
            start += u64::from(frames);
        }
        pcm
    }
    let frames = conduit_std_offers::SPEECH_FRAMES_PER_BLOCK;
    assert_eq!(converted(&[frames, frames, 16]), converted(&[25; 10]));
}

#[test]
fn malformed_wrong_profile_and_discontinuity_fail_before_state_moves() {
    let mut host = PcmProfileConversionHost::new(None);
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
fn completion_preserves_reply_order_and_resets_frame_position() {
    let mut host = PcmProfileConversionHost::new(Some(0));
    let mut output = Vec::new();
    let frame = block(0, 4, 7);
    let mut event = [0; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize];

    for reply in 0..2 {
        let length = PcmReplyEvent::Frame {
            reply,
            encoded: &frame,
        }
        .encode_into(&mut event)
        .unwrap();
        host.convert(&event[..length], &mut output).unwrap();
        let PcmReplyEvent::Frame {
            reply: actual,
            encoded,
        } = PcmReplyEvent::decode(&output).unwrap()
        else {
            panic!("expected converted frame")
        };
        assert_eq!(actual, reply);
        assert_eq!(
            PcmFrameHeader::decode_frame(encoded).unwrap().0.start_frame,
            0
        );

        let length = PcmReplyEvent::Completed { reply }
            .encode_into(&mut event)
            .unwrap();
        host.convert(&event[..length], &mut output).unwrap();
        assert_eq!(output, &event[..length]);
        assert_eq!(
            host.convert(&event[..length], &mut output)
                .unwrap_err()
                .code,
            FailureCode::InvalidInput
        );
    }
}

#[test]
fn observed_reply_blocks_preserve_pcm_and_fit_one_atomic_speaker_write() {
    let small = conduit_std_offers::SPEECH_FRAMES_PER_BLOCK;
    let large = conduit_std_offers::RYAN_REPLY_FRAMES_PER_BLOCK;
    assert_eq!(large, small * 4);
    let mut reply = PcmProfileConversionHost::new(Some(0));
    let mut ordinary = PcmProfileConversionHost::new(None);
    let mut encoded = [0; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize];
    let original = block(0, large, 7);
    let length = PcmReplyEvent::Frame {
        reply: 0,
        encoded: &original,
    }
    .encode_into(&mut encoded)
    .unwrap();
    let mut output = Vec::new();
    assert!(ordinary.convert(&original, &mut output).is_err());
    reply.convert(&encoded[..length], &mut output).unwrap();
    let PcmReplyEvent::Frame { reply: 0, encoded } = PcmReplyEvent::decode(&output).unwrap() else {
        panic!("expected PCM for the original reply");
    };
    let (header, payload) = PcmFrameHeader::decode_frame(encoded).unwrap();
    assert_eq!(
        header.frame_count,
        conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_FRAMES
    );
    assert!(payload.len() <= 4096);
    let reply_payload = payload.to_vec();
    let mut ordinary_payload = Vec::new();
    for position in 0..4 {
        ordinary
            .convert(&block(u64::from(position * small), small, 7), &mut output)
            .unwrap();
        ordinary_payload.extend_from_slice(PcmFrameHeader::decode_frame(&output).unwrap().1);
    }
    assert_eq!(reply_payload, ordinary_payload);
}
