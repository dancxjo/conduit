//! Deadline-aware finite pipe custody, including EOF after provider exit.
use super::*;
use std::{
    io::{PipeReader, PipeWriter},
    process::ExitStatus,
};

pub(super) struct CaptureBuffers {
    audio: Pipe,
    diagnostic: Pipe,
    output: PipeReader,
    writer: PipeWriter,
}

impl CaptureBuffers {
    pub(super) fn prepare(
        output_limit: usize,
        diagnostic_limit: usize,
    ) -> Result<Self, MicrophoneFailure> {
        Self::prepare_window(output_limit, diagnostic_limit, output_limit)
    }

    pub(super) fn prepare_window(
        output_limit: usize,
        diagnostic_limit: usize,
        window: usize,
    ) -> Result<Self, MicrophoneFailure> {
        if window == 0 || window > output_limit {
            return Err(MicrophoneFailure::InvalidLimits);
        }
        let (output, writer) =
            std::io::pipe().map_err(|_| MicrophoneFailure::InsufficientBacking)?;
        nonblocking(&output)?;
        #[cfg(target_os = "linux")]
        reserve_finite_capture_pipe(&output, output_limit);
        Ok(Self {
            audio: Pipe::prepare(window, output_limit)?,
            diagnostic: Pipe::prepare(diagnostic_limit, diagnostic_limit)?,
            output,
            writer,
        })
    }
}

pub(super) struct CapturePipes {
    child: Child,
    output: PipeReader,
    diagnostics: std::process::ChildStderr,
    audio: Pipe,
    diagnostic: Pipe,
    status: Option<ExitStatus>,
    started: Instant,
    timeout: Duration,
}

impl CapturePipes {
    pub(super) fn start(
        spawn: impl FnOnce(PipeWriter) -> Result<Child, MicrophoneFailure>,
        buffers: CaptureBuffers,
        started: Instant,
        timeout: Duration,
    ) -> Result<Self, MicrophoneFailure> {
        let CaptureBuffers {
            audio,
            diagnostic,
            output,
            writer,
        } = buffers;
        let mut child = spawn(writer)?;
        let diagnostics = match child
            .stderr
            .take()
            .ok_or(MicrophoneFailure::SpawnFailed)
            .and_then(|diagnostics| {
                nonblocking(&diagnostics)?;
                Ok(diagnostics)
            }) {
            Ok(diagnostics) => diagnostics,
            Err(error) => {
                stop(&mut child);
                return Err(error);
            }
        };
        Ok(Self {
            child,
            output,
            diagnostics,
            audio,
            diagnostic,
            status: None,
            started,
            timeout,
        })
    }

    pub(super) fn audio(&self) -> &[u8] {
        &self.audio.value.bytes
    }

    /// Release only an acknowledged PCM window. The provider deadline and
    /// remaining lifetime byte allowance survive reuse of the backing.
    pub(super) fn release_audio(&mut self) {
        self.audio.value.bytes.clear();
    }

    /// A full PCM window can defer stdout EOF indefinitely. Drain diagnostics
    /// first so an explicit discontinuity takes precedence over generic loss.
    pub(super) fn failed_after_diagnostics(&self) -> bool {
        self.diagnostic.eof && self.status.is_some_and(|status| !status.success())
    }

    pub(super) fn diagnostics(&self) -> &[u8] {
        &self.diagnostic.value.bytes
    }

    pub(super) fn finish(
        mut self,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<(ExitStatus, BoundedRead, BoundedRead), MicrophoneFailure> {
        let status = loop {
            if let Some(status) = self.poll(&mut cancelled)? {
                break status;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        Ok((
            status,
            std::mem::take(&mut self.audio.value),
            std::mem::take(&mut self.diagnostic.value),
        ))
    }

    pub(super) fn poll(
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
        validate_capture_continuity(self.diagnostics())?;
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

fn validate_capture_continuity(diagnostics: &[u8]) -> Result<(), MicrophoneFailure> {
    if [
        b"overrun!!!".as_slice(),
        b"fatal overrun:",
        b"capture stream format change?",
        b"Suspended. Trying resume.",
    ]
    .iter()
    .any(|message| {
        diagnostics
            .windows(message.len())
            .any(|part| part == *message)
    }) {
        return Err(MicrophoneFailure::CaptureDiscontinuity);
    }
    Ok(())
}

impl Drop for CapturePipes {
    fn drop(&mut self) {
        if self.status.is_none() {
            stop(&mut self.child);
        }
    }
}

struct Pipe {
    value: BoundedRead,
    window: usize,
    remaining: usize,
    eof: bool,
}
impl Pipe {
    fn prepare(window: usize, maximum: usize) -> Result<Self, MicrophoneFailure> {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(window)
            .map_err(|_| MicrophoneFailure::InsufficientBacking)?;
        Ok(Self {
            value: BoundedRead {
                bytes,
                overflowed: false,
            },
            window,
            remaining: maximum,
            eof: false,
        })
    }
    fn poll(&mut self, reader: &mut impl Read) -> Result<(), MicrophoneFailure> {
        if self.eof {
            return Ok(());
        }
        let mut buffer = [0_u8; 4096];
        // Preserve a full pending block under pressure. At the lifetime
        // limit, one extra byte distinguishes overflow from EOF.
        let space = self.window - self.value.bytes.len();
        let limit = if space >= self.remaining {
            self.remaining.saturating_add(1)
        } else {
            space
        }
        .min(buffer.len());
        if limit == 0 {
            return Ok(());
        }
        match reader.read(&mut buffer[..limit]) {
            Ok(0) => self.eof = true,
            Ok(count) => {
                if count > self.remaining {
                    return Err(MicrophoneFailure::OutputOverflow);
                }
                self.remaining -= count;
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

#[cfg(target_os = "linux")]
fn reserve_finite_capture_pipe(output: &PipeReader, output_limit: usize) {
    use std::os::fd::AsRawFd;
    // The selected capture is capped at 192,000 bytes. Linux rounds the
    // request up to its next supported pipe size without changing read timing.
    let Ok(requested) = libc::c_int::try_from(output_limit.min(MAXIMUM_RAW_PCM_BYTES)) else {
        return;
    };
    let fd = output.as_raw_fd();
    // SAFETY: both calls operate only on this owned, not-yet-shared pipe.
    let available = unsafe { libc::fcntl(fd, libc::F_GETPIPE_SZ) };
    if available >= 0 && available < requested {
        // Some Linux hosts disallow pipe growth. Keep the prior pipe capacity
        // on those hosts; provider overruns still fail as discontinuities.
        let _ = unsafe { libc::fcntl(fd, libc::F_SETPIPE_SZ, requested) };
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
