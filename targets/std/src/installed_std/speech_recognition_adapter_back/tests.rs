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
