//! Selected direct speaker custody for ordered reply events.
use super::{
    AlsaPlaybackTiming, HostedPlaybackSelection, PlaybackFailure, PlaybackReport, PlaybackSession,
};
use conduit_audio::{ObservedPcmDrain, PcmFrameHeader, PcmReplyEvent, ReplyPlaybackCompletion};
use sha2::{Digest, Sha256};
use std::task::Poll;

pub(crate) struct ReplyPlayback {
    speaker: PlaybackSession,
    next_reply: u64,
    next_segment: u64,
    has_frames: bool,
    drained_frames: u64,
    drained_blocks: u32,
    committed_pcm: Sha256,
    last_completed: Option<ObservedPcmDrain>,
    retired: bool,
    rearm: bool,
}

impl ReplyPlayback {
    pub(super) fn new(selection: HostedPlaybackSelection) -> Self {
        Self {
            speaker: PlaybackSession::resolved_direct_with_timing(
                selection,
                AlsaPlaybackTiming::OBSERVED_REPLY,
            ),
            next_reply: 0,
            next_segment: 0,
            has_frames: false,
            drained_frames: 0,
            drained_blocks: 0,
            committed_pcm: Sha256::new(),
            last_completed: None,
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
                self.last_completed = None;
                let (_, payload) = PcmFrameHeader::decode_frame(encoded)
                    .map_err(|_| PlaybackFailure::InvalidPcm)?;
                if self.write_frame(encoded, cooperative)?.is_pending() {
                    return Ok(Poll::Pending);
                }
                self.committed_pcm.update(payload);
                self.has_frames = true;
                Ok(Poll::Ready(None))
            }
            PcmReplyEvent::SegmentCompleted { reply, segment }
                if reply == self.next_reply && segment == self.next_segment && self.has_frames =>
            {
                let next = segment
                    .checked_add(1)
                    .ok_or(PlaybackFailure::InvalidLifecycle)?;
                if self.drain_segment(cooperative)?.is_pending() {
                    return Ok(Poll::Pending);
                }
                self.next_segment = next;
                Ok(Poll::Ready(None))
            }
            PcmReplyEvent::Completed { reply } if reply == self.next_reply => {
                let next = reply
                    .checked_add(1)
                    .ok_or(PlaybackFailure::InvalidLifecycle)?;
                if self.has_frames && self.drain_segment(cooperative)?.is_pending() {
                    return Ok(Poll::Pending);
                }
                let completion = if self.drained_blocks != 0 {
                    let observed = ObservedPcmDrain {
                        frames: self.drained_frames,
                        blocks: self.drained_blocks,
                        pcm_sha256: core::mem::take(&mut self.committed_pcm).finalize().into(),
                    };
                    self.last_completed = Some(observed);
                    ReplyPlaybackCompletion::Drained { reply, observed }
                } else {
                    self.last_completed = None;
                    ReplyPlaybackCompletion::Empty { reply }
                };
                self.next_reply = next;
                self.next_segment = 0;
                self.drained_frames = 0;
                self.drained_blocks = 0;
                Ok(Poll::Ready(Some(completion)))
            }
            _ => Err(PlaybackFailure::DiscontinuousInput),
        }
    }

    fn write_frame(
        &mut self,
        encoded: &[u8],
        cooperative: bool,
    ) -> Result<Poll<()>, PlaybackFailure> {
        #[cfg(target_os = "linux")]
        if let PlaybackSession::Alsa(speaker) = &mut self.speaker {
            if cooperative {
                return speaker.poll_write_frame(encoded);
            }
        }
        self.speaker.write_frame(encoded).map(Poll::Ready)
    }

    fn drain_segment(&mut self, cooperative: bool) -> Result<Poll<()>, PlaybackFailure> {
        match &mut self.speaker {
            PlaybackSession::Alsa(speaker) if cooperative => {
                if speaker.poll_drain()?.is_pending() {
                    return Ok(Poll::Pending);
                }
            }
            speaker => speaker.drain()?,
        }
        let observed = self.speaker.drained_pcm()?;
        self.drained_frames = self
            .drained_frames
            .checked_add(observed.frames)
            .ok_or(PlaybackFailure::InvalidLifecycle)?;
        self.drained_blocks = self
            .drained_blocks
            .checked_add(observed.blocks)
            .ok_or(PlaybackFailure::InvalidLifecycle)?;
        self.rearm = true;
        self.has_frames = false;
        Ok(Poll::Ready(()))
    }

    pub(super) fn finish(&mut self) -> Result<(), PlaybackFailure> {
        if self.has_frames || self.drained_blocks != 0 || self.retired {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        self.stop()
    }

    pub(super) fn stop(&mut self) -> Result<(), PlaybackFailure> {
        self.retired = true;
        self.speaker.stop()
    }

    pub(super) fn lifecycle(&self) -> super::PlaybackLifecycle {
        let lifecycle = self.speaker.lifecycle();
        if !self.retired
            && self.drained_blocks != 0
            && matches!(
                lifecycle,
                super::PlaybackLifecycle::Drained | super::PlaybackLifecycle::StoppedClosed
            )
        {
            return super::PlaybackLifecycle::Active;
        }
        lifecycle
    }

    pub(super) fn report(&self) -> PlaybackReport {
        let mut report = self.speaker.report();
        report.lifecycle = self.lifecycle();
        if let Some(observed) = &self.last_completed {
            report.metrics.frames_committed = observed.frames;
            report.metrics.blocks_committed = observed.blocks;
            report.committed_pcm_sha256 = format!(
                "{:x}",
                sha2::digest::Output::<Sha256>::from(observed.pcm_sha256)
            );
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosted_audio::{
        AlsaPlaybackObservation, FakePlaybackBehavior, PlaybackLifecycle, SOURCE_CLOCK_ID,
    };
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
            for segment in 0..2 {
                let n = PcmReplyEvent::Frame {
                    reply,
                    encoded: &frame,
                }
                .encode_into(&mut wire)
                .unwrap();
                assert_eq!(sink.event(&wire[..n]), Ok(None));
                let n = PcmReplyEvent::SegmentCompleted { reply, segment }
                    .encode_into(&mut wire)
                    .unwrap();
                assert_eq!(sink.event(&wire[..n]), Ok(None));
                assert_eq!(sink.lifecycle(), PlaybackLifecycle::Active);
                assert_eq!(sink.finish(), Err(PlaybackFailure::InvalidLifecycle));
                assert_eq!(
                    sink.event(&wire[..n]),
                    Err(PlaybackFailure::DiscontinuousInput)
                );
            }
            let n = PcmReplyEvent::Completed { reply }
                .encode_into(&mut wire)
                .unwrap();
            assert_eq!(
                sink.event(&wire[..n]),
                Ok(Some(ReplyPlaybackCompletion::Drained {
                    reply,
                    observed: conduit_audio::ObservedPcmDrain {
                        frames: 2,
                        blocks: 2,
                        pcm_sha256: { Sha256::digest([1, 2, 3, 4, 1, 2, 3, 4]).into() },
                    },
                }))
            );
            assert_eq!(
                sink.lifecycle(),
                super::super::PlaybackLifecycle::StoppedClosed
            );
            assert_eq!(sink.report().metrics.frames_committed, 2);
            assert_eq!(
                sink.event(&wire[..n]),
                Err(PlaybackFailure::DiscontinuousInput)
            );
        }
        sink.finish().unwrap();
        assert_eq!(sink.event(&wire), Err(PlaybackFailure::InvalidLifecycle));
    }
}
