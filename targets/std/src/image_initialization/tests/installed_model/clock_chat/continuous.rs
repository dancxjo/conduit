//! A separate endpoint Play supplies recorded perception to one resident Wake.
//! The bounded fixture handoff does not claim a protected cross-Host Cord.
use super::*;
use crate::{ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter};
use conduit_audio::{PcmChannelLayout, PcmClipView, PcmFrameHeader, PcmSampleRepresentation};

struct Clips(std::sync::mpsc::SyncSender<ExternalForeDelivery>);

impl ExternalForeOutputAdapter for Clips {
    fn deliver(&mut self, delivery: ExternalForeDelivery) -> Result<(), String> {
        self.0
            .try_send(delivery)
            .map_err(|_| "unexpected clip pressure".into())
    }
}

#[test]
#[ignore = "requires local Ollama, Whisper and two 16 kHz mono S16LE recordings"]
fn continuous_utterances_reach_the_joint_face() {
    run_continuous(1, "");
}

#[test]
#[ignore = "requires local Ollama, Whisper and two 16 kHz mono S16LE recordings"]
fn quiet_continuous_utterances_reach_the_joint_face() {
    run_continuous(
        25,
        "(minimum-rms-millionths = 2500, onset-window-frames = 12)",
    );
}

fn run_continuous(divisor: i16, settings: &str) {
    let mut samples = recorded_samples("CONDUIT_PROOF_CLOCK_PCM");
    samples.extend([0; 16000]);
    let second = samples.len();
    samples.extend(recorded_samples("CONDUIT_PROOF_ACTIVITY_PCM"));
    samples.extend([0; 16000]);
    for sample in &mut samples {
        *sample /= divisor;
    }
    let inputs = samples
        .chunks(1600)
        .enumerate()
        .map(|(index, block)| {
            let header = PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                16000,
                PcmChannelLayout::Mono,
                block.len().try_into().unwrap(),
                8,
                (index * 1600) as u64,
                false,
            )
            .unwrap();
            let pcm = block
                .iter()
                .flat_map(|s| s.to_le_bytes())
                .collect::<Vec<_>>();
            ExternalForeInput {
                front_port_id: "audio".into(),
                track: conduit_core::ConnectionTrack::Payload,
                bytes: header.encode_frame(&pcm).unwrap(),
            }
        })
        .collect::<Vec<_>>();
    let mut adapter = whisper_adapter();
    let language = crate::hosted_language::tests::request("language/english");
    let (request, start) = std::sync::mpsc::sync_channel(1);
    let (frames, events) = events::channel();
    let ready = frames.0.clone();
    let (send, receive) = std::sync::mpsc::sync_channel(2);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            crate::installed_std::run_pcm_endpoint(settings, &inputs, &mut Clips(send));
        });
        scope.spawn(move || {
            // Start only after the first acknowledged Face. Once listening,
            // recognize one clip ahead while the previous reading is handled.
            // Publication still waits for the owner's exact next turn.
            let Ok(first_request) = start.recv() else {
                return;
            };
            assert_eq!(first_request, 1);
            let mut end = 0;
            for index in 0..2 {
                let delivery = receive.recv().unwrap();
                assert_eq!(delivery.sequence, index);
                let clip = PcmClipView::decode(&delivery.bytes).unwrap();
                let header = clip.frames().next().unwrap().header;
                assert_eq!(header.clock_id(), 8);
                let first = header.start_frame() as usize;
                assert!(first >= end);
                end = first + clip.frame_count() as usize;
                assert_eq!(end > second, index == 1);
                let turn = interactions::controlled::prepare_at(
                    &samples[first..end],
                    first as u64,
                    |encoded| {
                        assert!(encoded == delivery.bytes.as_slice(), "endpoint PCM changed");
                        adapter
                            .recognize_clip(encoded, &language, || false)
                            .unwrap()
                    },
                );
                let recognized = std::time::Instant::now();
                if index != 0 {
                    let Ok(sequence) = start.recv() else { return };
                    assert_eq!(sequence, index + 1);
                }
                if ready.send(Event::Recognized(turn, recognized)).is_err() {
                    return;
                }
            }
            assert!(receive.recv().is_err());
        });
        run_joint_reading(Some(request), frames, events);
    });
}
