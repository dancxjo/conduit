//! Deadline-aware finite pipe custody, including EOF after provider exit.
use super::*;
use std::process::ExitStatus;

pub(super) const PIPE_READ_BYTES: usize = 4096;

pub(super) fn validate_capture_diagnostics(diagnostics: &[u8]) -> Result<(), MicrophoneFailure> {
    let contains = |needle: &[u8]| diagnostics.windows(needle.len()).any(|part| part == needle);
    if contains(b"overrun!!!")
        || contains(b"fatal overrun:")
        || contains(b"capture stream format change?")
        || contains(b"Suspended. Trying resume.")
    {
        return Err(MicrophoneFailure::CaptureDiscontinuity);
    }
    if contains(b"rate is not accurate") {
        return Err(MicrophoneFailure::InexactFormat);
    }
    Ok(())
}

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
            if cancelled() {
                return Err(MicrophoneFailure::Cancelled);
            }
            if let Some(result) = pipes.poll(child)? {
                return Ok(result);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    })();
    if result.is_err() {
        stop(child);
    }
    result
}

pub(super) struct CapturePipes {
    output: std::process::ChildStdout,
    diagnostics: std::process::ChildStderr,
    audio: Pipe,
    diagnostic: Pipe,
    status: Option<ExitStatus>,
    started: Instant,
    timeout: Duration,
}

impl CapturePipes {
    pub(super) fn attach(
        child: &mut Child,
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
            output,
            diagnostics,
            audio: Pipe::new(output_limit),
            diagnostic: Pipe::new(diagnostic_limit),
            status: None,
            started,
            timeout,
        })
    }

    pub(super) fn poll(
        &mut self,
        child: &mut Child,
    ) -> Result<Option<(ExitStatus, BoundedRead, BoundedRead)>, MicrophoneFailure> {
        Ok(self.poll_progress(child)?.map(|status| {
            let take = |pipe: &mut Pipe| BoundedRead {
                bytes: std::mem::take(&mut pipe.value.bytes),
                overflowed: pipe.value.overflowed,
            };
            (status, take(&mut self.audio), take(&mut self.diagnostic))
        }))
    }
    pub(super) fn poll_progress(
        &mut self,
        child: &mut Child,
    ) -> Result<Option<ExitStatus>, MicrophoneFailure> {
        self.poll_capture_progress(child, true)
    }

    pub(super) fn poll_capture_progress(
        &mut self,
        child: &mut Child,
        read_audio: bool,
    ) -> Result<Option<ExitStatus>, MicrophoneFailure> {
        if self.timed_out() {
            return Err(MicrophoneFailure::Timeout);
        }
        // Keep checking diagnostics while downstream admission holds audio.
        self.diagnostic.poll(&mut self.diagnostics)?;
        if read_audio {
            self.audio.poll(&mut self.output)?;
        }
        if self.status.is_none() {
            self.status = child
                .try_wait()
                .map_err(|_| MicrophoneFailure::ProviderLost)?;
        }
        Ok(self
            .status
            .filter(|_| self.audio.eof && self.diagnostic.eof))
    }

    pub(super) fn timed_out(&self) -> bool {
        self.started.elapsed() >= self.timeout
    }

    pub(super) fn renew_progress_deadline(&mut self) {
        self.started = Instant::now();
    }

    pub(super) fn audio(&self) -> &[u8] {
        &self.audio.value.bytes
    }

    pub(super) fn consume_audio(&mut self, length: usize) {
        let bytes = &mut self.audio.value.bytes;
        bytes.copy_within(length.., 0);
        bytes.truncate(bytes.len() - length);
    }

    #[cfg(target_os = "linux")]
    pub(super) fn audio_pipe_pressure(&self) -> Option<(libc::c_int, libc::c_int)> {
        use std::os::fd::AsRawFd;

        let fd = self.output.as_raw_fd();
        let mut pending: libc::c_int = 0;
        // SAFETY: the owned pipe remains open and FIONREAD writes one c_int.
        let status = unsafe { libc::ioctl(fd, libc::FIONREAD, &mut pending) };
        // SAFETY: F_GETPIPE_SZ only queries this live descriptor.
        let capacity = unsafe { libc::fcntl(fd, libc::F_GETPIPE_SZ) };
        (status == 0 && pending >= 0 && capacity > 0).then_some((pending, capacity))
    }

    pub(super) fn diagnostics(&self) -> &[u8] {
        &self.diagnostic.value.bytes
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
        let mut buffer = [0_u8; PIPE_READ_BYTES];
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
