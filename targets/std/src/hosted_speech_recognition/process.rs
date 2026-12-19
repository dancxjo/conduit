//! Poll one exact Whisper child and its bounded diagnostic pipe.
use super::WhisperFailure;
use std::process::{Child, Command, ExitStatus};
use std::task::Poll;
use std::time::{Duration, Instant};

mod diagnostics;

pub(super) fn spawn(command: &mut Command) -> Result<Child, WhisperFailure> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn().map_err(|_| WhisperFailure::SpawnFailed)
}

pub(super) struct WhisperProcess {
    child: Child,
    diagnostics: diagnostics::Diagnostics,
    started: Instant,
    status: Option<ExitStatus>,
}

impl WhisperProcess {
    pub(super) fn prepare(mut child: Child) -> Result<Self, WhisperFailure> {
        let diagnostics = child
            .stderr
            .take()
            .ok_or(WhisperFailure::ReadFailed)
            .and_then(diagnostics::Diagnostics::prepare);
        match diagnostics {
            Ok(diagnostics) => Ok(Self {
                child,
                diagnostics,
                started: Instant::now(),
                status: None,
            }),
            Err(error) => {
                stop(&mut child);
                Err(error)
            }
        }
    }

    pub(super) fn poll(
        &mut self,
        timeout: Duration,
        cancelled: bool,
    ) -> Result<Poll<usize>, WhisperFailure> {
        if cancelled {
            return Err(WhisperFailure::Cancelled);
        }
        if self.started.elapsed() >= timeout {
            return Err(WhisperFailure::Timeout);
        }
        let diagnostics = self.diagnostics.poll()?;
        if self.status.is_none() {
            self.status = self
                .child
                .try_wait()
                .map_err(|_| WhisperFailure::ProviderLost)?;
        }
        match (self.status, diagnostics) {
            (Some(status), Some(bytes)) if status.success() => Ok(Poll::Ready(bytes)),
            (Some(_), Some(_)) => Err(WhisperFailure::ProviderLost),
            _ => Ok(Poll::Pending),
        }
    }
}

impl Drop for WhisperProcess {
    fn drop(&mut self) {
        // Descendants can retain diagnostic writers after the leader exits.
        stop(&mut self.child);
    }
}

fn stop(child: &mut Child) {
    crate::hosted_process::terminate(child);
    let _ = child.wait();
}

#[cfg(all(test, unix))]
mod tests;
