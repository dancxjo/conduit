//! Selected direct speaker custody for ordered reply events.
use super::{HostedPlaybackSelection, PlaybackFailure, PlaybackReport, PlaybackSession};
use conduit_audio::{PcmReplyEvent, ReplyPlaybackCompletion};
use std::task::Poll;

pub(crate) struct ReplyPlayback {
    speaker: PlaybackSession,
    next_reply: u64,
    has_frames: bool,
    retired: bool,
    rearm: bool,
}

impl ReplyPlayback {
    pub(super) fn new(selection: HostedPlaybackSelection) -> Self {
        Self {
            speaker: PlaybackSession::resolved_direct(selection),
            next_reply: 0,
            has_frames: false,
            retired: false,
            rearm: false,
        }
    }

    pub(super) fn event(
        &mut self,
        bytes: &[u8],
    ) -> Result<Option<ReplyPlaybackCompletion>, PlaybackFailure> {
        match self.poll_event(bytes, false)? {
            Poll::Ready(completion) => Ok(completion),
            Poll::Pending => Err(PlaybackFailure::InvalidLifecycle),
        }
    }

    pub(super) fn poll_event(
        &mut self,
        bytes: &[u8],
        cooperative: bool,
    ) -> Result<Poll<Option<ReplyPlaybackCompletion>>, PlaybackFailure> {
        if self.retired {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        match PcmReplyEvent::decode(bytes).map_err(|_| PlaybackFailure::InvalidPcm)? {
            PcmReplyEvent::Frame { reply, encoded } if reply == self.next_reply => {
                if self.rearm {
                    self.speaker.reset_drained_reply()?;
                    self.rearm = false;
                }
                #[cfg(target_os = "linux")]
                if let PlaybackSession::Alsa(speaker) = &mut self.speaker {
                    if cooperative {
                        match speaker.poll_write_frame(encoded) {
                            Ok(Poll::Pending) => return Ok(Poll::Pending),
                            Ok(Poll::Ready(())) => {}
                            Err(failure) => {
                                eprintln!(
                                    "rehearsal speaker frame failed for reply {reply} after {} committed frames: {failure:?}",
                                    speaker.metrics().frames_committed
                                );
                                return Err(failure);
                            }
                        }
                        self.has_frames = true;
                        return Ok(Poll::Ready(None));
                    }
                }
                self.speaker.write_frame(encoded)?;
                self.has_frames = true;
                Ok(Poll::Ready(None))
            }
            PcmReplyEvent::Completed { reply } if reply == self.next_reply => {
                let next = reply
                    .checked_add(1)
                    .ok_or(PlaybackFailure::InvalidLifecycle)?;
                let completion = if self.has_frames {
                    match &mut self.speaker {
                        PlaybackSession::Alsa(speaker) if cooperative => {
                            if speaker.lifecycle() != super::PlaybackLifecycle::DrainRequested {
                                eprintln!(
                                    "rehearsal speaker completion entered for reply {reply} after {} committed frames",
                                    speaker.metrics().frames_committed
                                );
                            }
                            match speaker.poll_drain() {
                                Ok(Poll::Pending) => return Ok(Poll::Pending),
                                Ok(Poll::Ready(())) => {}
                                Err(failure) => {
                                    eprintln!("rehearsal speaker drain failed for reply {reply}: {failure:?}");
                                    return Err(failure);
                                }
                            }
                        }
                        speaker => speaker.drain()?,
                    }
                    self.rearm = true;
                    ReplyPlaybackCompletion::Drained {
                        reply,
                        observed: self.speaker.drained_pcm()?,
                    }
                } else {
                    ReplyPlaybackCompletion::Empty { reply }
                };
                self.next_reply = next;
                self.has_frames = false;
                Ok(Poll::Ready(Some(completion)))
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
    use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};

    #[test]
    fn two_replies_drain_independently_before_flow_closure() {
        let selected = HostedPlaybackSelection::deterministic_fake(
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
            FakePlaybackBehavior::Success,
        );
        let mut sink = ReplyPlayback::new(selected);
        let frame = PcmFrameHeader::new(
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
        .unwrap();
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
                    observed: conduit_audio::ObservedPcmDrain {
                        frames: 1,
                        blocks: 1,
                        pcm_sha256: {
                            use sha2::{Digest, Sha256};
                            Sha256::digest([1, 2, 3, 4]).into()
                        },
                    },
                }))
            );
            assert_eq!(
                sink.lifecycle(),
                super::super::PlaybackLifecycle::StoppedClosed
            );
            assert_eq!(sink.report().metrics.frames_committed, 1);
            assert_eq!(
                sink.event(&wire[..n]),
                Err(PlaybackFailure::DiscontinuousInput)
            );
        }
        sink.finish().unwrap();
        assert_eq!(sink.event(&wire), Err(PlaybackFailure::InvalidLifecycle));
    }
}
