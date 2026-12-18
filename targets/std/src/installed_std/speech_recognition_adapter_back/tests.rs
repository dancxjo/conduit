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
    let preparation_probe = crate::allocation_probe::begin();
    let mut host = SpeechWindowToClipHost::new();
    assert_eq!(
        preparation_probe.finish_bytes(),
        2 * WINDOW_PCM_BYTES + MAXIMUM_PCM_CLIP_BYTES
    );
    let first = frame(48_000, PcmChannelLayout::StereoLeftRight, 0, 480);
    let second = frame(48_000, PcmChannelLayout::StereoLeftRight, 480, 480);
    let probe = crate::allocation_probe::begin();
    host.push(&first).unwrap();
    host.push(&second).unwrap();
    let encoded = host.close().unwrap();
    assert_eq!(probe.finish_bytes(), 0);
    let clip = conduit_audio::decode_pcm_clip(encoded).unwrap();
    assert_eq!(*clip.profile.sample_rate_hz(), 16_000);
    assert_eq!(*clip.profile.layout(), PcmChannelLayout::Mono);
    assert_eq!(clip.frame_count, 320);
}

#[test]
fn separate_windows_retain_absolute_capture_positions_on_the_normalized_grid() {
    let clip_at = |rate: u32, start: u64| {
        let mut host = SpeechWindowToClipHost::new();
        for offset in [0, 480] {
            host.push(&frame(rate, PcmChannelLayout::Mono, start + offset, 480))
                .unwrap();
        }
        host.close().unwrap().to_vec()
    };
    let first = clip_at(16_000, 26_240);
    let second = clip_at(16_000, 86_240);
    assert_ne!(first, second);
    for (encoded, start, frames) in [
        (first, 26_240, 960),
        (second, 86_240, 960),
        (clip_at(48_000, 5), 2, 320),
    ] {
        let clip = conduit_audio::decode_pcm_clip(&encoded).unwrap();
        assert_eq!(*clip.profile.clock_id(), 77);
        assert_eq!(clip.blocks[0].header.start_frame(), start);
        assert_eq!(clip.frame_count, frames);
    }
}

#[test]
fn normalized_capture_is_independent_of_input_block_boundaries() {
    let pcm: Vec<_> = (0_i16..801).flat_map(i16::to_le_bytes).collect();
    let normalize = |partition: &[usize]| {
        let mut host = SpeechWindowToClipHost::new();
        let mut first = 0;
        for &frames in partition {
            let header = PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                44_100,
                PcmChannelLayout::Mono,
                frames as u16,
                77,
                17 + first as u64,
                false,
            )
            .unwrap();
            let next = first + frames;
            host.push(&header.encode_frame(&pcm[first * 2..next * 2]).unwrap())
                .unwrap();
            first = next;
        }
        assert_eq!(first * 2, pcm.len());
        host.close().unwrap().to_vec()
    };
    assert_eq!(normalize(&[801]), normalize(&[1, 79, 320, 401]));
}
