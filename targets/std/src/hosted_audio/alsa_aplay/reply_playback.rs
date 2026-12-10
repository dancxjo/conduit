//! Drain a checked speaker between replies, independently of Flow closure.

use super::{AlsaAplaySession, PlaybackFailure, PlaybackLifecycle, ReplyPlaybackCompletion};
use conduit_audio::PcmReplyEvent;

impl AlsaAplaySession {
    pub(crate) fn play_reply_event(
        &mut self,
        encoded: &[u8],
    ) -> Result<Option<ReplyPlaybackCompletion>, PlaybackFailure> {
        self.check_reply_session()?;
        match PcmReplyEvent::decode(encoded).map_err(|_| PlaybackFailure::InvalidPcm)? {
            PcmReplyEvent::Frame { reply, encoded } if reply == self.next_reply => {
                let before = self.metrics.frames_committed;
                self.write_frame(encoded)?;
                super::super::reply_frame_progress::record(
                    &mut self.reply_frame_progress,
                    reply,
                    self.metrics.frames_committed - before,
                );
                Ok(None)
            }
            PcmReplyEvent::Completed { reply } if reply == self.next_reply => {
                let next = reply
                    .checked_add(1)
                    .ok_or(PlaybackFailure::InvalidLifecycle)?;
                let completion = if self.child.is_some() {
                    self.drain()?;
                    ReplyPlaybackCompletion::Drained { reply }
                } else {
                    ReplyPlaybackCompletion::Empty { reply }
                };
                super::super::reply_frame_progress::record(
                    &mut self.reply_frame_progress,
                    reply,
                    0,
                );
                self.next_reply = next;
                self.last_reply_completion = Some(completion);
                Ok(Some(completion))
            }
            _ => Err(PlaybackFailure::DiscontinuousInput),
        }
    }

    pub(crate) fn finish_reply_playback(&mut self) -> Result<(), PlaybackFailure> {
        self.check_reply_session()?;
        if self.child.is_some() {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        self.stop()
    }

    fn check_reply_session(&self) -> Result<(), PlaybackFailure> {
        if self.prepared_start.is_none()
            || self.retired
            || !matches!(
                self.lifecycle,
                PlaybackLifecycle::ResolvedAvailable
                    | PlaybackLifecycle::Started
                    | PlaybackLifecycle::FirstFrameCommitted
                    | PlaybackLifecycle::Active
                    | PlaybackLifecycle::StoppedClosed
            )
        {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        Ok(())
    }
}
