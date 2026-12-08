//! Bounded process transport below provider-specific admission and semantics.
pub(crate) mod layout;
mod prepared;
pub(crate) mod stream;
pub(crate) use prepared::PreparedProcess;

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub(crate) struct ProcessRequest<'a> {
    pub program: &'a Path,
    pub arguments: &'a [OsString],
    pub environment: &'a [(OsString, OsString)],
    pub stdin: &'a [u8],
    pub maximum_stdout_bytes: usize,
    pub maximum_stderr_bytes: usize,
    pub timeout: Duration,
    pub require_process_group: bool,
}
#[derive(Debug)]
pub(crate) enum ProcessError {
    InvalidRequest(&'static str),
    Unsupported(&'static str),
    Launch(io::Error),
}
#[derive(Clone, Debug)]
pub(crate) enum ProcessTerminal {
    Exited(ExitStatus),
    TimedOut,
    Cancelled,
    ProviderLost(String),
}
#[derive(Debug, Default)]
pub(crate) struct CapturedOutput {
    pub retained: Vec<u8>,
    pub observed_bytes: u64,
}
#[derive(Debug)]
pub(crate) struct ProcessReport {
    pub terminal: ProcessTerminal,
    pub stdout: CapturedOutput,
    pub stderr: CapturedOutput,
    pub elapsed_millis: u64,
    pub launched: bool,
    /// The selected stdout bound established retirement before another cause.
    pub stdout_bound_retired: bool,
}
const RETIREMENT: Duration = Duration::from_millis(100);
const POLL: Duration = Duration::from_millis(2);

pub(crate) fn run_process(
    request: &ProcessRequest<'_>,
    cancelled: impl Fn() -> bool,
) -> Result<ProcessReport, ProcessError> {
    run_process_with_input_bound(request, 256, cancelled)
}

/// Explicit larger startup payloads use the same polling/retirement path.
/// Existing operations retain their original 256-byte entrance.
pub(crate) fn run_process_with_input_bound(
    request: &ProcessRequest<'_>,
    maximum_input_bytes: usize,
    cancelled: impl Fn() -> bool,
) -> Result<ProcessReport, ProcessError> {
    PreparedProcess::validate(request, maximum_input_bytes)?;
    let started = Instant::now();
    // Preserve the legacy entrance's cancellation timing before preparation.
    if cancelled() {
        return Ok(report(
            ProcessTerminal::Cancelled,
            CapturedOutput::default(),
            CapturedOutput::default(),
            started,
            false,
        ));
    }
    PreparedProcess::prepare(request, maximum_input_bytes)?.run_at(
        request.stdin,
        cancelled,
        started,
        false,
    )
}

/// A selected provider may separately admit a larger finite wire response.
/// Ordinary/funded entrances keep their existing 131116-byte capture ceiling.
#[cfg(test)]
pub(crate) fn run_process_with_input_and_output_bounds(
    request: &ProcessRequest<'_>,
    maximum_input_bytes: usize,
    maximum_stdout_bytes: usize,
    cancelled: impl Fn() -> bool,
) -> Result<ProcessReport, ProcessError> {
    PreparedProcess::validate_with_output_bound(
        request,
        maximum_input_bytes,
        maximum_stdout_bytes,
    )?;
    let started = Instant::now();
    if cancelled() {
        return Ok(report(
            ProcessTerminal::Cancelled,
            CapturedOutput::default(),
            CapturedOutput::default(),
            started,
            false,
        ));
    }
    PreparedProcess::prepare_with_output_bound(request, maximum_input_bytes, maximum_stdout_bytes)?
        .run_at(request.stdin, cancelled, started, true)
}
impl PreparedProcess {
    pub(crate) fn run(
        self,
        payload: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<ProcessReport, ProcessError> {
        self.run_at(payload, cancelled, Instant::now(), false)
    }
    fn run_at(
        mut self,
        payload: &[u8],
        cancelled: impl Fn() -> bool,
        started: Instant,
        stop_at_stdout_bound: bool,
    ) -> Result<ProcessReport, ProcessError> {
        let (terminal, launched, stdout_bound_retired) =
            self.capture_at(payload, cancelled, started, stop_at_stdout_bound)?;
        let mut result = report(terminal, self.out, self.err, started, launched);
        result.stdout_bound_retired = stdout_bound_retired;
        Ok(result)
    }

    pub(crate) fn capture(
        &mut self,
        payload: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<(ProcessTerminal, bool), ProcessError> {
        let (terminal, _, bounded) = self.capture_at(payload, cancelled, Instant::now(), true)?;
        Ok((terminal, bounded))
    }

    fn capture_at(
        &mut self,
        payload: &[u8],
        cancelled: impl Fn() -> bool,
        started: Instant,
        stop_at_stdout_bound: bool,
    ) -> Result<(ProcessTerminal, bool, bool), ProcessError> {
        for capture in [&mut self.out, &mut self.err] {
            capture.retained.clear();
            capture.observed_bytes = 0;
        }
        if payload.len() > self.maximum_input_bytes || payload.is_empty() != self.input_is_empty {
            return Err(ProcessError::InvalidRequest(
                "invalid bounded process input",
            ));
        }
        if cancelled() {
            return Ok((ProcessTerminal::Cancelled, false, false));
        }
        let diagnostic = &mut self.diagnostic;
        let out = &mut self.out;
        let err = &mut self.err;
        let child = self.command.spawn().map_err(ProcessError::Launch)?;
        let mut guard = ChildGuard(child, false);
        let child = &mut guard.0;
        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut stderr = child.stderr.take().expect("piped stderr");
        let mut stdin = child.stdin.take();
        let preparation = prepare_pipe(&stdout)
            .and_then(|()| prepare_pipe(&stderr))
            .and_then(|()| {
                if let Some(input) = &stdin {
                    prepare_pipe(input)
                } else {
                    Ok(())
                }
            });
        let mut out_eof = false;
        let mut err_eof = false;
        let mut sent = 0;
        if let Err(error) = preparation {
            terminate(child);
            let _ = child.wait();
            guard.1 = true;
            return Ok((
                ProcessTerminal::ProviderLost(prepared::provider_error(
                    diagnostic,
                    format_args!("{error}"),
                )),
                true,
                false,
            ));
        }
        let mut terminal = None;
        let mut retired_at = None;
        let mut stdout_bound_retired = false;
        loop {
            if terminal.is_none() {
                if cancelled() {
                    terminal = Some(ProcessTerminal::Cancelled);
                } else if started.elapsed() >= self.timeout {
                    terminal = Some(ProcessTerminal::TimedOut);
                } else {
                    match child.try_wait() {
                        Ok(Some(status)) => terminal = Some(ProcessTerminal::Exited(status)),
                        Ok(None) => {}
                        Err(error) => {
                            terminal = Some(ProcessTerminal::ProviderLost(
                                prepared::provider_error(diagnostic, format_args!("{error}")),
                            ))
                        }
                    }
                }
            }
            if terminal.is_some() && retired_at.is_none() {
                terminate(child);
                stdin.take();
                retired_at = Some(Instant::now());
            }
            if let Some(input) = &mut stdin {
                // Large startup writes are admitted only on Unix's nonblocking
                // pipes. Never retry a write without returning to the deadline.
                match input.write(&payload[sent..]) {
                    Ok(0) => {
                        terminal = Some(ProcessTerminal::ProviderLost(prepared::provider_error(
                            diagnostic,
                            format_args!("process stdin closed before delivery"),
                        )))
                    }
                    Ok(size) => {
                        sent += size;
                        if sent == payload.len() {
                            stdin.take();
                        }
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(error) => {
                        terminal = Some(ProcessTerminal::ProviderLost(prepared::provider_error(
                            diagnostic,
                            format_args!("process stdin: {error}"),
                        )))
                    }
                }
            }
            for result in [
                drain(&mut stdout, out, self.maximum_stdout_bytes, &mut out_eof),
                drain(&mut stderr, err, self.maximum_stderr_bytes, &mut err_eof),
            ] {
                if let Err(error) = result {
                    record_pipe_failure(&mut terminal, error, diagnostic);
                }
            }
            if stop_at_stdout_bound
                && terminal.is_none()
                && out.observed_bytes > self.maximum_stdout_bytes as u64
            {
                stdout_bound_retired = true;
                terminal = Some(ProcessTerminal::ProviderLost(prepared::provider_error(
                    diagnostic,
                    format_args!("process stdout exceeded its admitted ceiling"),
                )));
            }
            if let Some(retired) = retired_at {
                if out_eof && err_eof {
                    break;
                }
                if retired.elapsed() >= RETIREMENT {
                    if matches!(terminal, Some(ProcessTerminal::Exited(_))) {
                        terminal = Some(ProcessTerminal::ProviderLost(prepared::provider_error(
                            diagnostic,
                            format_args!("descendant pipe did not retire within bound"),
                        )));
                    }
                    break;
                }
            }
            thread::sleep(POLL);
        }
        // Kill precedes reap; there are no pipe-reader threads to join. Dropping the
        // captured pipe handles also retires descriptors held by escaped descendants.
        let _ = child.wait();
        guard.1 = true;
        Ok((
            terminal.expect("terminal process"),
            true,
            stdout_bound_retired,
        ))
    }
}
// Retirement can discover a broken pipe after cancellation or the deadline.
// That cleanup failure must not replace the already established terminal cause.
fn record_pipe_failure(
    terminal: &mut Option<ProcessTerminal>,
    error: io::Error,
    diagnostic: &mut Option<String>,
) {
    if terminal.is_none() || matches!(terminal, Some(ProcessTerminal::Exited(_))) {
        *terminal = Some(ProcessTerminal::ProviderLost(prepared::provider_error(
            diagnostic,
            format_args!("process pipe: {error}"),
        )));
    }
}

fn report(
    terminal: ProcessTerminal,
    stdout: CapturedOutput,
    stderr: CapturedOutput,
    started: Instant,
    launched: bool,
) -> ProcessReport {
    ProcessReport {
        terminal,
        stdout,
        stderr,
        elapsed_millis: started.elapsed().as_millis().try_into().unwrap_or(u64::MAX),
        launched,
        stdout_bound_retired: false,
    }
}
struct ChildGuard(Child, bool);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if !self.1 {
            terminate(&mut self.0);
            let _ = self.0.wait();
        }
    }
}
pub(crate) fn terminate(child: &mut Child) {
    #[cfg(unix)]
    unsafe {
        // The child is spawned as leader of its own group. Also kill that group
        // after leader exit so descendants cannot retain inherited pipe writers.
        libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
    }
    let _ = child.kill();
}
#[cfg(unix)]
pub(crate) fn prepare_pipe(pipe: &impl std::os::fd::AsRawFd) -> io::Result<()> {
    let fd = pipe.as_raw_fd();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(not(unix))]
pub(crate) fn prepare_pipe<T>(_: &T) -> io::Result<()> {
    Ok(())
}
#[cfg(unix)]
fn available<T>(_: &T) -> io::Result<bool> {
    Ok(true)
}
#[cfg(windows)]
fn available(pipe: &impl std::os::windows::io::AsRawHandle) -> io::Result<bool> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn PeekNamedPipe(
            handle: *mut c_void,
            buffer: *mut c_void,
            size: u32,
            read: *mut u32,
            available: *mut u32,
            remaining: *mut u32,
        ) -> i32;
    }
    let mut bytes = 0;
    let success = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut bytes,
            std::ptr::null_mut(),
        )
    };
    if success == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(109) {
            return Ok(true);
        }
        return Err(error);
    }
    Ok(bytes > 0)
}
#[cfg(not(any(unix, windows)))]
fn available<T>(_: &T) -> io::Result<bool> {
    Ok(false)
}
#[cfg(unix)]
trait Pipe: Read {}
#[cfg(unix)]
impl<T: Read> Pipe for T {}
#[cfg(windows)]
trait Pipe: Read + std::os::windows::io::AsRawHandle {}
#[cfg(windows)]
impl<T: Read + std::os::windows::io::AsRawHandle> Pipe for T {}
#[cfg(not(any(unix, windows)))]
trait Pipe: Read {}
#[cfg(not(any(unix, windows)))]
impl<T: Read> Pipe for T {}
fn drain(
    pipe: &mut impl Pipe,
    output: &mut CapturedOutput,
    maximum: usize,
    eof: &mut bool,
) -> io::Result<()> {
    if *eof || !available(pipe)? {
        return Ok(());
    }
    let mut buffer = [0; 4096];
    // One read per iteration bounds mandatory work even for an infinite writer.
    match pipe.read(&mut buffer) {
        Ok(0) => *eof = true,
        Ok(size) => {
            output.observed_bytes = output.observed_bytes.saturating_add(size as u64);
            let retained = size.min(maximum.saturating_sub(output.retained.len()));
            output.retained.extend_from_slice(&buffer[..retained]);
        }
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) => {}
        #[cfg(windows)]
        Err(error) if error.raw_os_error() == Some(109) => *eof = true,
        Err(error) => return Err(error),
    }
    Ok(())
}
#[cfg(test)]
#[path = "hosted_process_tests.rs"]
mod tests;

#[cfg(test)]
mod prepared_tests;
