//! Real Planner and browser kernel. The test observes the output request before device I/O.
use super::*;
#[test]
fn installed_filter_chain_requires_output_authority_and_retains_history() {
    let source = r#"plot making {
 pitch: keep Frequency(440Hz) for this play
 every: time/every(40ms)
 continuous-tone: audio/continuous-tone
 low-pass: audio/dsp/low-pass(12345)
 low-pass-2: audio/dsp/low-pass(8192)
 literal: scalar/literal(500000)
 apply-gain: audio/apply-gain
 continuous-play: audio/continuous-play
 pitch.current >> continuous-tone.frequency
 every.tick >> continuous-tone.cadence
 continuous-tone.audio >> low-pass.source-audio
 low-pass.audio >> low-pass-2.source-audio
 low-pass-2.audio >> apply-gain.source-audio
 literal >> apply-gain.amplitude
 apply-gain.audio >> continuous-play.audio
}"#;
    let (mut session, started) = prepare(fixture::with_output(&[source], true)).unwrap();
    let mut progress = started.progress;
    let mut blocks = 0;
    let mut phase = 0u32;
    let mut history = [0i64; 2];
    for _ in 0..16 {
        let TourProgress::Effect(effect) = progress else {
            panic!("instrument stopped after {blocks} blocks")
        };
        match *effect {
            TourHostEffect::Timer(timer) => assert_eq!(timer.duration_millis, 40),
            TourHostEffect::AudioIo(audio) => {
                assert_eq!(audio.active_play_id, started.play.active_play_id.as_str());
                let hex = audio.frame_hex.unwrap();
                let frame: Vec<_> = (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect();
                let (header, pcm) = conduit_audio::PcmFrameHeader::decode_frame(&frame).unwrap();
                assert_eq!(header.start_frame, blocks * 2000);
                assert_eq!(header.frame_count, 2000);
                assert_eq!(pcm.len(), 4000);
                for bytes in pcm.as_chunks::<2>().0 {
                    let ramp = i64::from((phase >> 14) & 0xffff);
                    let mut value = match phase >> 30 {
                        0 => ramp,
                        1 => 65535 - ramp,
                        2 => -ramp,
                        _ => ramp - 65535,
                    } / 8;
                    phase = phase.wrapping_add(((440_u64 << 32) / 48000) as u32);
                    for (state, weight) in history.iter_mut().zip([12345, 8192]) {
                        value = (value * (16384 - weight) + *state * weight) / 16384;
                        *state = value;
                    }
                    assert_eq!(i64::from(i16::from_le_bytes(*bytes)), value / 2);
                }
                blocks += 1;
                if blocks == 3 {
                    break;
                }
            }
            _ => panic!("unexpected effect"),
        }
        progress = session.advance().unwrap();
    }
    assert_eq!(blocks, 3);
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}
