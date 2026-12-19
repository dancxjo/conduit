//! Poll the retained Ryan child without draining ahead of the PCM Cord.
use super::{EspeakFailure, EspeakSpeechAdapter};
use crate::hosted_process::{prepare_pipe, terminate};
use std::io::{self, Read, Write};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

pub(super) const SCRIPT: &str = include_str!("ryan_worker.py");
const FRAME_BYTES: usize = 4;
const MAX_TEXT: usize = 1024;
const MAX_PACKET: usize = 8192;
const MAX_DIAGNOSTICS: usize = 4096;

pub(super) struct RyanWorker {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    diagnostic: ChildStderr,
    diagnostic_bytes: usize,
    request: [u8; FRAME_BYTES + MAX_TEXT],
    request_len: usize,
    sent: usize,
    started: Instant,
    timeout: Duration,
    header: [u8; FRAME_BYTES],
    header_bytes: usize,
    packet_remaining: usize,
    ready: bool,
}

impl RyanWorker {
    #[cfg(unix)]
    pub(super) fn start(adapter: &EspeakSpeechAdapter) -> Result<Self, EspeakFailure> {
        use std::os::unix::process::CommandExt;
        let mut child = Command::new(&adapter.discovery.executable)
            .args(["-B", "-s", "-P", "-c", SCRIPT])
            .arg(&adapter.discovery.engine)
            .env_clear()
            .envs(adapter.environment.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|_| EspeakFailure::SpawnFailed)?;
        let input = child.stdin.take().expect("piped Ryan stdin");
        let output = child.stdout.take().expect("piped Ryan stdout");
        let diagnostic = child.stderr.take().expect("piped Ryan stderr");
        if prepare_pipe(&input)
            .and_then(|()| prepare_pipe(&output))
            .and_then(|()| prepare_pipe(&diagnostic))
            .is_err()
        {
            terminate(&mut child);
            let _ = child.wait();
            return Err(EspeakFailure::SpawnFailed);
        }
        Ok(Self {
            child,
            input,
            output,
            diagnostic,
            diagnostic_bytes: 0,
            request: [0; FRAME_BYTES + MAX_TEXT],
            request_len: 0,
            sent: 0,
            started: Instant::now(),
            timeout: adapter.timeout,
            header: [0; FRAME_BYTES],
            header_bytes: 0,
            packet_remaining: 0,
            ready: false,
        })
    }

    #[cfg(not(unix))]
    pub(super) fn start(_: &EspeakSpeechAdapter) -> Result<Self, EspeakFailure> {
        Err(EspeakFailure::InvalidProvider)
    }

    pub(super) fn is_ready(&self) -> bool {
        self.ready
    }

    pub(super) fn active(&self) -> bool {
        self.request_len != 0
    }

    pub(super) fn begin(&mut self, text: &str) -> Result<(), EspeakFailure> {
        if self.active() || text.is_empty() || text.len() > MAX_TEXT {
            return Err(EspeakFailure::InvalidText);
        }
        self.request[..FRAME_BYTES].copy_from_slice(&(text.len() as u32).to_le_bytes());
        self.request[FRAME_BYTES..FRAME_BYTES + text.len()].copy_from_slice(text.as_bytes());
        self.request_len = FRAME_BYTES + text.len();
        self.sent = 0;
        self.started = Instant::now();
        self.diagnostic_bytes = 0;
        Ok(())
    }

    pub(super) fn poll_ready(
        &mut self,
        cancelled: impl Fn() -> bool,
    ) -> Result<bool, EspeakFailure> {
        self.check_progress(cancelled)?;
        if !self.ready {
            match self.read_header()? {
                None => return Ok(false),
                Some(0) => self.ready = true,
                Some(_) => return Err(EspeakFailure::InvalidWav),
            }
        }
        Ok(true)
    }

    fn check_progress(&mut self, cancelled: impl Fn() -> bool) -> Result<(), EspeakFailure> {
        if cancelled() {
            return Err(EspeakFailure::Cancelled);
        }
        if self.started.elapsed() >= self.timeout {
            return Err(EspeakFailure::Timeout);
        }
        let mut diagnostic = [0; 512];
        self.diagnostic_bytes += pending(self.diagnostic.read(&mut diagnostic))?.unwrap_or(0);
        if self.diagnostic_bytes > MAX_DIAGNOSTICS {
            return Err(EspeakFailure::ProviderLost);
        }
        Ok(())
    }

    fn read_header(&mut self) -> Result<Option<usize>, EspeakFailure> {
        let Some(count) = pending(self.output.read(&mut self.header[self.header_bytes..]))? else {
            return Ok(None);
        };
        if count == 0 {
            return Err(EspeakFailure::ProviderLost);
        }
        self.header_bytes += count;
        if self.header_bytes != FRAME_BYTES {
            return Ok(None);
        }
        self.header_bytes = 0;
        Ok(Some(u32::from_le_bytes(self.header) as usize))
    }

    /// None means pending, zero means this request ended, and positive reads
    /// are raw bytes from the current packet.
    pub(super) fn poll_read(
        &mut self,
        destination: &mut [u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<usize>, EspeakFailure> {
        if !self.active() || destination.is_empty() {
            return Err(EspeakFailure::InvalidText);
        }
        if !self.poll_ready(cancelled)? {
            return Ok(None);
        }
        if self.sent < self.request_len {
            match pending(self.input.write(&self.request[self.sent..self.request_len]))? {
                Some(0) => return Err(EspeakFailure::ProviderLost),
                Some(count) => self.sent += count,
                None => {}
            }
            if self.sent < self.request_len {
                return Ok(None);
            }
        }

        if self.packet_remaining == 0 {
            let Some(length) = self.read_header()? else {
                return Ok(None);
            };
            if length == 0 {
                self.request[..self.request_len].fill(0);
                self.request_len = 0;
                return Ok(Some(0));
            }
            if length > MAX_PACKET || !length.is_multiple_of(2) {
                return Err(EspeakFailure::InvalidWav);
            }
            self.packet_remaining = length;
        }

        let extent = destination.len().min(self.packet_remaining);
        let result = pending(self.output.read(&mut destination[..extent]))?;
        if let Some(count) = result {
            if count == 0 {
                return Err(EspeakFailure::ProviderLost);
            }
            self.packet_remaining -= count;
        }
        Ok(result)
    }
}

impl Drop for RyanWorker {
    fn drop(&mut self) {
        terminate(&mut self.child);
        let _ = self.child.wait();
    }
}

fn pending(result: io::Result<usize>) -> Result<Option<usize>, EspeakFailure> {
    match result {
        Ok(count) => Ok(Some(count)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(None)
        }
        Err(_) => Err(EspeakFailure::ProviderLost),
    }
}
