use super::*;

fn frame(rate: u32, layout: PcmChannelLayout, start: u64, frames: u16) -> Vec<u8> {
    let channels = usize::from(layout.channels());
    let mut payload = Vec::with_capacity(usize::from(frames) * channels * 2);
    for index in 0..usize::from(frames) {
        let value = (index as i16).wrapping_mul(8);
        for _ in 0..channels {
            payload.extend_from_slice(&value.to_le_bytes());
        }
    }
    PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        rate,
        layout,
        frames,
        77,
        start,
        false,
    )
    .unwrap()
    .encode_frame(&payload)
    .unwrap()
}

#[test]
fn browser_shaped_pcm_normalizes_to_one_canonical_whisper_clip() {
    let mut host = SpeechWindowToClipHost::new();
    host.push(&frame(48_000, PcmChannelLayout::StereoLeftRight, 0, 480))
        .unwrap();
    host.push(&frame(48_000, PcmChannelLayout::StereoLeftRight, 480, 480))
        .unwrap();
    let allocated_clip = host.clip.as_ptr();
    let encoded = host.finish_window().unwrap();
    assert_eq!(encoded.as_ptr(), allocated_clip);
    let clip = conduit_audio::decode_pcm_clip(encoded).unwrap();
    assert_eq!(*clip.profile.sample_rate_hz(), 16_000);
    assert_eq!(*clip.profile.layout(), PcmChannelLayout::Mono);
    assert_eq!(clip.frame_count, 320);
}

#[test]
fn window_upsamples_a_maximum_block_after_rejecting_clock_overflow() {
    let mut host = SpeechWindowToClipHost::new();
    let overflow = frame(48_000, PcmChannelLayout::StereoLeftRight, u64::MAX, 1);
    assert!(host
        .push(&overflow)
        .unwrap_err()
        .contains("clock extent overflow"));
    assert_eq!(host.window.retained_items(), 0);

    host.push(&frame(
        8_000,
        PcmChannelLayout::Mono,
        0,
        MAXIMUM_PCM_FRAMES_PER_BLOCK,
    ))
    .unwrap();
    let allocated_clip = host.clip.as_ptr();
    let encoded = host.finish_window().unwrap();
    assert_eq!(encoded.as_ptr(), allocated_clip);
    let clip = conduit_audio::decode_pcm_clip(encoded).unwrap();
    assert_eq!(
        clip.frame_count,
        u32::from(MAXIMUM_PCM_FRAMES_PER_BLOCK) * 2
    );
    assert_eq!(clip.blocks[0].payload[..8], [0, 0, 0, 0, 8, 0, 8, 0]);
}

#[test]
fn consecutive_windows_keep_one_clock_and_resampling_phase() {
    let mut host = SpeechWindowToClipHost::new();
    let storage = host.clip.as_ptr();
    let source_rate = 22_050;
    let first = frame(source_rate, PcmChannelLayout::Mono, 900, 1);
    let second = frame(source_rate, PcmChannelLayout::Mono, 901, 4);
    host.push(&first).unwrap();
    let first = host.finish_window().unwrap();
    assert_eq!(first.as_ptr(), storage);
    let clip = conduit_audio::PcmClipView::decode(first).unwrap();
    assert_eq!(clip.frame_count(), 1);
    assert_eq!(clip.frames().next().unwrap().header.start_frame(), 0);

    // An endpoint releases storage while keeping the source clock admission.
    assert!(host.finish_window().is_err());
    assert!(host
        .push(&frame(source_rate, PcmChannelLayout::Mono, 902, 2))
        .is_err());
    host.push(&second).unwrap();
    let second = host.finish_window().unwrap();
    assert_eq!(second.as_ptr(), storage);
    let clip = conduit_audio::PcmClipView::decode(second).unwrap();
    assert_eq!(clip.frame_count(), 3);
    let block = clip.frames().next().unwrap();
    assert_eq!(block.header.start_frame(), 1);
    assert_eq!(block.header.clock_id(), 77);
    assert_eq!(block.payload, &[0, 0, 8, 0, 24, 0]);

    host.cancel();
    assert!(host
        .push(&frame(source_rate, PcmChannelLayout::Mono, 905, 2))
        .is_err());
}
