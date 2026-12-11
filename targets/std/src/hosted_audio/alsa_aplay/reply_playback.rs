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
                let invoked = std::time::Instant::now();
                let gap = self.last_commit.map(|last| invoked.duration_since(last));
                self.write_frame(encoded).map(|()| None).inspect_err(|failure| {
                    eprintln!(
                        "conduit-proof playback-end stage=member-write-failure reply={reply} failure={failure:?} gap_before_write_us={:?} write_call_us={} metrics={:?}",
                        gap.map(|elapsed| elapsed.as_micros()),
                        invoked.elapsed().as_micros(),
                        self.metrics
                    );
                })
            }
            PcmReplyEvent::Completed { reply } if reply == self.next_reply => {
                let next = reply
                    .checked_add(1)
                    .ok_or(PlaybackFailure::InvalidLifecycle)?;
                let completion = if let Some(child) = self.child.as_ref() {
                    let pid = child.id();
                    if let Ok(stamp) =
                        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                    {
                        eprintln!("conduit-proof playback-end stage=member-received-completion reply={reply} pid={pid} frames_committed={} epoch_ns={}", self.metrics.frames_committed, stamp.as_nanos());
                    }
                    self.drain()?;
                    ReplyPlaybackCompletion::Drained { reply }
                } else {
                    ReplyPlaybackCompletion::Empty { reply }
                };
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
