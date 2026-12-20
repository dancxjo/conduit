//! Poll a single direct ALSA period while preserving pipe backpressure.
use super::*;
use std::task::Poll;

impl AlsaAplaySession {
    /// Attempt one complete period on the selected Linux pipe.
    /// Pending leaves the original frame uncommitted for the caller to retain.
    pub fn poll_write_frame(&mut self, encoded: &[u8]) -> Result<Poll<()>, PlaybackFailure> {
        if !matches!(
            self.lifecycle,
            PlaybackLifecycle::ResolvedAvailable
                | PlaybackLifecycle::Started
                | PlaybackLifecycle::FirstFrameCommitted
                | PlaybackLifecycle::Active
        ) {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        let (header, payload) =
            PcmFrameHeader::decode_frame(encoded).map_err(|_| PlaybackFailure::InvalidPcm)?;
        self.validate_header(header)?;
        // Linux pipe writes of at most PIPE_BUF bytes are atomic, including
        // under nonblocking pressure. An unexpected partial write is terminal.
        if payload.len() > libc::PIPE_BUF {
            return Err(PlaybackFailure::InvalidPcm);
        }
        if self.child.is_none() {
            self.open()?;
        }
        if self.child_exited()? {
            return Err(self.classify_terminal_failure());
        }
        let started = Instant::now();
        let stdin = self
            .stdin
            .as_mut()
            .ok_or(PlaybackFailure::InvalidLifecycle)?;
        if !self.poll_writes {
            crate::hosted_process::prepare_pipe(&*stdin)
                .map_err(|_| PlaybackFailure::WriteFailed)?;
            self.poll_writes = true;
        }
        match stdin.write(payload) {
            Ok(count) if count == payload.len() => {
                self.record_frame_commit(header, payload, started);
                Ok(Poll::Ready(()))
            }
            Ok(_) => {
                self.lifecycle = PlaybackLifecycle::Failed;
                Err(PlaybackFailure::WriteFailed)
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                Ok(Poll::Pending)
            }
            Err(error) => Err(self.classify_write_failure(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{frame, selection};
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn full_pipe_does_not_commit_a_period_or_discontinuity() {
        let mut session = AlsaAplaySession::resolved(selection());
        let mut child = Command::new("/bin/sh")
            .args(["-c", "kill -STOP $$; exit 0"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        crate::hosted_process::prepare_pipe(&stdin).unwrap();
        loop {
            match stdin.write(&[0; libc::PIPE_BUF]) {
                Ok(count) => assert_eq!(count, libc::PIPE_BUF),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => panic!("fill playback pipe: {error}"),
            }
        }
        session.stdin = Some(stdin);
        session.child = Some(child);
        session.lifecycle = PlaybackLifecycle::Started;
        assert_eq!(session.poll_write_frame(&frame(0, true)), Ok(Poll::Pending));
        assert_eq!(session.metrics.blocks_committed, 0);
        assert_eq!(session.metrics.discontinuities, 0);
        assert_eq!(session.expected_start_frame, None);
        session.stop().unwrap();
    }

    #[test]
    fn ready_pipe_commits_exactly_one_period_and_drains() {
        let mut session = AlsaAplaySession::resolved(selection());
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        session.stdin = child.stdin.take();
        session.child = Some(child);
        session.lifecycle = PlaybackLifecycle::Started;
        assert_eq!(
            session.poll_write_frame(&frame(0, true)),
            Ok(Poll::Ready(()))
        );
        assert_eq!(session.metrics.blocks_committed, 1);
        assert_eq!(session.metrics.frames_committed, u64::from(PERIOD_FRAMES));
        assert_eq!(session.metrics.discontinuities, 1);
        session.drain().unwrap();
    }
}
