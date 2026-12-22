//! Exercise the ordinary spoken reader with fixture speaker receipts.
use super::*;
use crate::spoken_face_mask::{
    available_mask_show, ObservedReadingPacket, SpokenChatReply, SpokenFaceRefusal, SpokenSegment,
    SpokenTurnOutcome,
};
use conduit_audio::{ObservedPcmDrain, ReplyPlaybackCompletion};

#[derive(Default)]
pub(super) struct Reading {
    session: Option<SpokenChatReply>,
    streams: Vec<String>,
    pending: Option<SpokenSegment>,
    spoken: String,
    next_packet: u64,
    pub(super) completed: Vec<String>,
    pub(super) refresh_withheld: bool,
}

impl Reading {
    pub(super) fn first_packet_pending(&self) -> bool {
        self.next_packet == 0 && self.pending.is_some()
    }

    pub(super) fn observe(&mut self, face: &Face) {
        if self.session.is_none() {
            let Some(stream) = face.properties.iter().find_map(|property| {
                let FacePropertyValue::Text(stream) = &property.value else {
                    return None;
                };
                (property.name == CHAT_REPLY_STREAM && !self.streams.contains(stream))
                    .then_some(stream)
            }) else {
                return;
            };
            self.streams.push(stream.clone());
            self.session = Some(
                SpokenChatReply::new(face.clone(), available_mask_show(face), stream).unwrap(),
            );
        } else {
            if let Some(packet) = self.pending.take() {
                assert_eq!(
                    self.session
                        .as_mut()
                        .unwrap()
                        .refresh(face.clone(), available_mask_show(face)),
                    Err(SpokenFaceRefusal::SpeechPressure.into()),
                );
                self.refresh_withheld = true;
                self.acknowledge_fixture_drain(packet);
            }
            self.session
                .as_mut()
                .unwrap()
                .refresh(face.clone(), available_mask_show(face))
                .unwrap();
        }

        while let Some(packet) = self
            .session
            .as_mut()
            .unwrap()
            .next_segment_up_to(conduit_tongues::MAXIMUM_SPEAKABLE_SEGMENT_BYTES)
            .unwrap()
        {
            if self.next_packet == 0 {
                self.pending = Some(packet);
                return;
            }
            self.acknowledge_fixture_drain(packet);
        }
        if self.session.as_ref().unwrap().is_complete().unwrap() {
            self.completed.push(std::mem::take(&mut self.spoken));
            self.session = None;
        }
    }

    fn acknowledge_fixture_drain(&mut self, packet: SpokenSegment) {
        let speaker = bind_active_play(
            &"fixture/speaker-plan".into(),
            &"fixture/speaker-host".into(),
            &"fixture/speaker-boot".into(),
            1,
        );
        self.spoken.push_str(&packet.segment.text);
        let exact = ObservedReadingPacket::prepare(
            packet,
            self.next_packet,
            speaker.clone(),
            "ab".repeat(32),
        )
        .unwrap();
        let completion = |reply| {
            ReplyPlaybackCompletion::Drained {
                reply,
                observed: ObservedPcmDrain {
                    frames: 480,
                    blocks: 1,
                    pcm_sha256: [0x12; 32],
                },
            }
            .encode()
        };
        assert_eq!(
            exact.observed_delivery(&speaker, &completion(self.next_packet + 1)),
            Err(SpokenFaceRefusal::SpeechReceipt),
        );
        let receipt = self
            .session
            .as_mut()
            .unwrap()
            .acknowledge(
                exact
                    .observed_delivery(&speaker, &completion(self.next_packet))
                    .unwrap(),
            )
            .unwrap();
        if let Some(receipt) = receipt {
            assert_eq!(receipt.outcome, SpokenTurnOutcome::Completed);
        }
        self.next_packet += 1;
    }
}
