//! Selected direct speaker custody for ordered reply events.
use super::{
    staged::StagedPlaybackSession, HostedPlaybackSelection, PlaybackFailure, PlaybackReport,
};
use conduit_audio::{PcmReplyEvent, ReplyPlaybackCompletion};

pub(crate) struct ReplyPlayback {
    speaker: StagedPlaybackSession,
    next_reply: u64,
    has_frames: bool,
    retired: bool,
}

impl ReplyPlayback {
    pub(super) fn new(selection: HostedPlaybackSelection) -> Result<Self, String> {
        Ok(Self {
            speaker: StagedPlaybackSession::prepare_replies(selection)?,
            next_reply: 0,
            has_frames: false,
            retired: false,
        })
    }

    pub(super) fn event(
        &mut self,
        bytes: &[u8],
    ) -> Result<Option<ReplyPlaybackCompletion>, PlaybackFailure> {
        if self.retired {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        match PcmReplyEvent::decode(bytes).map_err(|_| PlaybackFailure::InvalidPcm)? {
            PcmReplyEvent::Frame { reply, encoded } if reply == self.next_reply => {
                self.speaker.write_frame(encoded)?;
                self.has_frames = true;
                Ok(None)
            }
            PcmReplyEvent::Completed { reply } if reply == self.next_reply => {
                let next = reply
                    .checked_add(1)
                    .ok_or(PlaybackFailure::InvalidLifecycle)?;
                let completion = if self.has_frames {
                    ReplyPlaybackCompletion::Drained {
                        reply,
                        observed: self.speaker.drain_reply()?,
                    }
                } else {
                    ReplyPlaybackCompletion::Empty { reply }
                };
                self.next_reply = next;
                self.has_frames = false;
                Ok(Some(completion))
            }
            _ => Err(PlaybackFailure::DiscontinuousInput),
        }
    }

    pub(super) fn finish(&mut self) -> Result<(), PlaybackFailure> {
        if self.has_frames || self.retired {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        self.stop()
    }

    pub(super) fn stop(&mut self) -> Result<(), PlaybackFailure> {
        self.retired = true;
        self.speaker.stop()
    }

    pub(super) fn lifecycle(&self) -> super::PlaybackLifecycle {
        self.speaker.lifecycle()
    }

    pub(super) fn report(&self) -> PlaybackReport {
        self.speaker.report()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosted_audio::{AlsaPlaybackObservation, FakePlaybackBehavior, SOURCE_CLOCK_ID};
    use conduit_audio::{
        ObservedPcmDrain, PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation,
    };
    use sha2::{Digest, Sha256};

    fn selection(behavior: FakePlaybackBehavior) -> HostedPlaybackSelection {
        HostedPlaybackSelection::deterministic_fake(
            AlsaPlaybackObservation {
                card_index: 1,
                card_id: "REPLY_TEST".into(),
                card_name: "Reply test".into(),
                device: 0,
                device_name: "Reply test".into(),
                base_identity: "fixture/reply".into(),
            },
            "boot/reply".into(),
            conduit_core::OfferGeneration(1),
            behavior,
        )
    }

    fn frame() -> Vec<u8> {
        PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            48_000,
            PcmChannelLayout::StereoLeftRight,
            1,
            SOURCE_CLOCK_ID,
            0,
            false,
        )
        .unwrap()
        .encode_frame(&[1, 2, 3, 4])
        .unwrap()
    }

    #[test]
    fn two_replies_drain_independently_before_flow_closure() {
        let mut sink = ReplyPlayback::new(selection(FakePlaybackBehavior::Success)).unwrap();
        let frame = frame();
        let mut wire = [0; conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_INPUT_BYTES as usize];
        for reply in 0..2 {
            let n = PcmReplyEvent::Frame {
                reply,
                encoded: &frame,
            }
            .encode_into(&mut wire)
            .unwrap();
            assert_eq!(sink.event(&wire[..n]), Ok(None));
            assert_eq!(sink.finish(), Err(PlaybackFailure::InvalidLifecycle));
            let n = PcmReplyEvent::Completed { reply }
                .encode_into(&mut wire)
                .unwrap();
            assert_eq!(
                sink.event(&wire[..n]),
                Ok(Some(ReplyPlaybackCompletion::Drained {
                    reply,
                    observed: ObservedPcmDrain {
                        frames: 1,
                        blocks: 1,
                        pcm_sha256: Sha256::digest([1, 2, 3, 4]).into(),
                    },
                }))
            );
            assert!(sink.report().drain_completed);
            assert_eq!(sink.report().metrics.frames_committed, 1);
            assert_eq!(
                sink.event(&wire[..n]),
                Err(PlaybackFailure::DiscontinuousInput)
            );
        }
        sink.finish().unwrap();
        assert_eq!(sink.event(&wire), Err(PlaybackFailure::InvalidLifecycle));
    }

    #[test]
    fn failed_reply_drain_never_becomes_a_completion_receipt() {
        let mut sink = ReplyPlayback::new(selection(FakePlaybackBehavior::DrainFailure)).unwrap();
        let frame = frame();
        let mut wire = [0; conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_INPUT_BYTES as usize];
        let n = PcmReplyEvent::Frame {
            reply: 0,
            encoded: &frame,
        }
        .encode_into(&mut wire)
        .unwrap();
        assert_eq!(sink.event(&wire[..n]), Ok(None));
        let n = PcmReplyEvent::Completed { reply: 0 }
            .encode_into(&mut wire)
            .unwrap();
        assert_eq!(sink.event(&wire[..n]), Err(PlaybackFailure::DrainFailed));
        assert!(!sink.report().drain_completed);
        assert_eq!(sink.stop(), Err(PlaybackFailure::DrainFailed));
    }
}
