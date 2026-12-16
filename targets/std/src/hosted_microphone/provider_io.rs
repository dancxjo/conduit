//! Deadline-aware finite pipe custody, including EOF after provider exit.
use super::*;
use std::process::ExitStatus;

pub(super) fn collect(
    child: &mut Child,
    output_limit: usize,
    diagnostic_limit: usize,
    started: Instant,
    timeout: Duration,
    mut cancelled: impl FnMut() -> bool,
) -> Result<(ExitStatus, BoundedRead, BoundedRead), MicrophoneFailure> {
    let result = (|| {
        let mut pipes =
            CapturePipes::attach(child, output_limit, diagnostic_limit, started, timeout)?;
        loop {
            if let Some(status) = pipes.poll(&mut cancelled)? {
                return Ok((status, pipes.audio.value, pipes.diagnostic.value));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    })();
    if result.is_err() {
        stop(child);
    }
    result
}

struct CapturePipes<'a> {
    child: &'a mut Child,
    output: std::process::ChildStdout,
    diagnostics: std::process::ChildStderr,
    audio: Pipe,
    diagnostic: Pipe,
    status: Option<ExitStatus>,
    started: Instant,
    timeout: Duration,
}

impl<'a> CapturePipes<'a> {
    fn attach(
        child: &'a mut Child,
        output_limit: usize,
        diagnostic_limit: usize,
        started: Instant,
        timeout: Duration,
    ) -> Result<Self, MicrophoneFailure> {
        let output = child.stdout.take().ok_or(MicrophoneFailure::SpawnFailed)?;
        let diagnostics = child.stderr.take().ok_or(MicrophoneFailure::SpawnFailed)?;
        nonblocking(&output)?;
        nonblocking(&diagnostics)?;
        Ok(Self {
            child,
            output,
            diagnostics,
            audio: Pipe::new(output_limit),
            diagnostic: Pipe::new(diagnostic_limit),
            status: None,
            started,
            timeout,
        })
    }

    fn poll(
        &mut self,
        cancelled: impl FnOnce() -> bool,
    ) -> Result<Option<ExitStatus>, MicrophoneFailure> {
        if cancelled() {
            return Err(MicrophoneFailure::Cancelled);
        }
        if self.started.elapsed() >= self.timeout {
            return Err(MicrophoneFailure::Timeout);
        }
        // At most one read per pipe keeps cancellation and timeout observable
        // even when the provider keeps writing after the caller starts polling.
        self.audio.poll(&mut self.output)?;
        self.diagnostic.poll(&mut self.diagnostics)?;
        if self.status.is_none() {
            self.status = self
                .child
                .try_wait()
                .map_err(|_| MicrophoneFailure::ProviderLost)?;
        }
        if self.audio.eof && self.diagnostic.eof {
            Ok(self.status)
        } else {
            Ok(None)
        }
    }
}

struct Pipe {
    value: BoundedRead,
    maximum: usize,
    eof: bool,
}
impl Pipe {
    fn new(maximum: usize) -> Self {
        Self {
            value: BoundedRead {
                bytes: Vec::with_capacity(maximum),
                overflowed: false,
            },
            maximum,
            eof: false,
        }
    }
    fn poll(&mut self, reader: &mut impl Read) -> Result<(), MicrophoneFailure> {
        if self.eof {
            return Ok(());
        }
        let mut buffer = [0_u8; 4096];
        match reader.read(&mut buffer) {
            Ok(0) => self.eof = true,
            Ok(count) => {
                let remaining = self.maximum.saturating_sub(self.value.bytes.len());
                if count > remaining {
                    return Err(MicrophoneFailure::OutputOverflow);
                }
                self.value.bytes.extend_from_slice(&buffer[..count]);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                ) => {}
            Err(_) => return Err(MicrophoneFailure::ReadFailed),
        }
        Ok(())
    }
}

#[cfg(unix)]
fn nonblocking(pipe: &impl std::os::fd::AsRawFd) -> Result<(), MicrophoneFailure> {
    let fd = pipe.as_raw_fd();
    // SAFETY: the owned live pipe supplies a valid descriptor; fcntl only
    // inspects/updates its flags, retaining ownership with the Child stream.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(MicrophoneFailure::ReadFailed);
    }
    Ok(())
}

#[cfg(not(unix))]
fn nonblocking<T>(_: &T) -> Result<(), MicrophoneFailure> {
    // ALSA capture has no supported non-Unix pipe implementation. Refuse before
    // reading rather than entering an unbounded blocking operation.
    Err(MicrophoneFailure::InvalidProvider)
}
