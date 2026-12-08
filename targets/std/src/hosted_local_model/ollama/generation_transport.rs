//! Cancellation of one already-admitted asynchronous GenerateFlow effect.
//!
//! The existing process owner polls at 2 ms and allows 100 ms for pipe retirement
//! after killing its process group. The selected Unix curl profile is qualified
//! with a two-second cancellation-to-reaped-worker test ceiling. This is a
//! measured hosted profile, not a hard real-time guarantee against OS failure,
//! uninterruptible kernel work, hostile escaped descendants, or continued remote
//! inference. Closing curl does not unload the shared Ollama server's model.
//!
//! Inventory, initialization, synchronous model operations and text streaming
//! retain their existing transports. One worker admits the existing 16 MiB raw
//! response ceiling plus 4096 diagnostic bytes, separately from model weights.
//! Exceeding the wire ceiling fails instead of parsing a truncated body. The
//! ordinary process entrance retains its smaller capture policy.
use super::LocalModelAdapterTerminal;
use crate::hosted_process::{PreparedProcess, ProcessRequest, ProcessTerminal};
use std::{
    ffi::OsString,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const MAXIMUM_REQUEST_BYTES: usize = 8 * 1024 * 1024;
const MAXIMUM_RESPONSE_BYTES: usize = super::MAXIMUM_INVENTORY_BYTES;
const MAXIMUM_DIAGNOSTIC_BYTES: usize = 4_096;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

const CURL_ARGUMENTS: [&str; 9] = [
    "--silent",
    "--show-error",
    "--fail",
    "--max-time",
    super::REQUEST_TIMEOUT_SECONDS,
    "--header",
    "content-type: application/json",
    "--data-binary",
    "@-",
];
const COMPLETION_PATH: &str = "/api/generate";
const MAXIMUM_CURL_PROGRAM_BYTES: usize = 4096;

#[derive(Clone)]
pub(super) struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub(super) fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    #[cfg(target_os = "linux")]
    pub(super) fn backing_bytes() -> usize {
        std::alloc::Layout::new::<[usize; 2]>()
            .extend(std::alloc::Layout::new::<AtomicBool>())
            .expect("fixed generation cancellation layout")
            .0
            .pad_to_align()
            .size()
    }

    pub(super) fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub(super) fn reset(&self) {
        self.0.store(false, Ordering::Release);
    }

    fn requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Selected command preparation and its bounded spawn residual, plus the
/// request buffer. The initialized adapter retains the selected executable.
#[cfg(target_os = "linux")]
pub(super) fn prepared_transport_backing_bytes(
    endpoint: &str,
    program: &std::path::Path,
) -> Result<usize, &'static str> {
    validate_program(program)?;
    let url_bytes = endpoint
        .len()
        .checked_add(COMPLETION_PATH.len())
        .ok_or("generation URL backing overflow")?;
    let mut argument_lengths = CURL_ARGUMENTS
        .iter()
        .map(|value| value.len())
        .chain([url_bytes]);
    let layout = crate::hosted_process::layout::process_layout(
        program.as_os_str().len(),
        argument_lengths.clone(),
        MAXIMUM_RESPONSE_BYTES,
        MAXIMUM_DIAGNOSTIC_BYTES,
    )?;
    // The caller-owned argv and fixed LC_ALL pair coexist with the Command.
    argument_lengths.try_fold(
        MAXIMUM_REQUEST_BYTES
            .checked_add(layout.preparation_bytes)
            .and_then(|n| n.checked_add(layout.spawn_bytes))
            .and_then(|n| n.checked_add("LC_ALL".len() + "C".len()))
            .ok_or("generation command backing overflow")?,
        |bytes, length| bytes.checked_add(length).ok_or("generation argument backing overflow"),
    )
}

pub(super) struct Transport {
    process: PreparedProcess,
    request: Vec<u8>,
    cancellation: Cancellation,
}

pub(super) fn select_program() -> Result<std::path::PathBuf, String> {
    let search_path = std::env::var_os("PATH").unwrap_or_default();
    let program = std::env::split_paths(&search_path)
        .map(|directory| directory.join("curl"))
        .find(|candidate| executable(candidate))
        .and_then(|candidate| candidate.canonicalize().ok())
        .ok_or("prepare generation transport: curl executable is unavailable")?;
    validate_program(&program)?;
    Ok(program)
}

fn validate_program(program: &std::path::Path) -> Result<(), &'static str> {
    if !program.is_absolute() || program.as_os_str().len() > MAXIMUM_CURL_PROGRAM_BYTES {
        return Err("generation transport requires a bounded absolute curl path");
    }
    Ok(())
}

impl Transport {
    #[cfg(test)]
    pub(super) fn prepare(endpoint: &str) -> Result<Self, String> {
        Self::prepare_program(endpoint, &select_program()?)
    }

    pub(super) fn prepare_program(endpoint: &str, executable: &std::path::Path) -> Result<Self, String> {
        validate_program(executable)?;
        let mut url = String::with_capacity(endpoint.len() + COMPLETION_PATH.len());
        url.push_str(endpoint);
        url.push_str(COMPLETION_PATH);
        let mut arguments = CURL_ARGUMENTS
            .map(OsString::from)
            .into_iter()
            .chain([url.into()]);
        let arguments: [OsString; CURL_ARGUMENTS.len() + 1] =
            std::array::from_fn(|_| arguments.next().expect("fixed curl arguments"));
        let environment = [(OsString::from("LC_ALL"), OsString::from("C"))];
        let request = ProcessRequest {
            program: executable,
            arguments: &arguments,
            environment: &environment,
            // Select a piped stdin. The actual request bytes arrive at capture.
            stdin: b"{}",
            maximum_stdout_bytes: MAXIMUM_RESPONSE_BYTES,
            maximum_stderr_bytes: MAXIMUM_DIAGNOSTIC_BYTES,
            timeout: REQUEST_TIMEOUT,
            require_process_group: true,
        };
        let prepare = if cfg!(conduit_prepared_process_layout) {
            PreparedProcess::prepare_funded_with_output_bound
        } else {
            PreparedProcess::prepare_with_output_bound
        };
        let process = prepare(&request, MAXIMUM_REQUEST_BYTES, MAXIMUM_RESPONSE_BYTES)
            .map_err(|error| format!("prepare generation process: {error:?}"))?;
        Ok(Self {
            process,
            request: Vec::with_capacity(MAXIMUM_REQUEST_BYTES),
            cancellation: Cancellation::new(),
        })
    }

    pub(super) fn cancellation(&self) -> Cancellation {
        self.cancellation.clone()
    }

    pub(super) fn generate_json(
        &mut self,
        request: &impl serde::Serialize,
    ) -> Result<&[u8], LocalModelAdapterTerminal> {
        super::wire_buffer::serialize_into(&mut self.request, MAXIMUM_REQUEST_BYTES, request)
            .map_err(|error| {
                if error.io_error_kind() == Some(io::ErrorKind::WriteZero) {
                    LocalModelAdapterTerminal::Refused
                } else {
                    LocalModelAdapterTerminal::InvalidStructuredResult
                }
            })?;
        capture(&mut self.process, &self.cancellation, &self.request)
    }

    #[cfg(test)]
    fn generate(&mut self, body: &[u8]) -> Result<&[u8], LocalModelAdapterTerminal> {
        capture(&mut self.process, &self.cancellation, body)
    }
}

fn capture<'a>(
    process: &'a mut PreparedProcess,
    cancellation: &Cancellation,
    body: &[u8],
) -> Result<&'a [u8], LocalModelAdapterTerminal> {
    let (terminal, bound_retired) = process
        .capture(body, || cancellation.requested())
        .map_err(|_| LocalModelAdapterTerminal::ProviderLost)?;
    let result = finish(&terminal, bound_retired, process.stdout().observed_bytes);
    process.recycle_diagnostic(terminal);
    result?;
    Ok(&process.stdout().retained)
}

fn finish(
    terminal: &ProcessTerminal,
    bound_retired: bool,
    observed_bytes: u64,
) -> Result<(), LocalModelAdapterTerminal> {
    match terminal {
        ProcessTerminal::Cancelled => Err(LocalModelAdapterTerminal::Cancelled),
        ProcessTerminal::TimedOut => Err(LocalModelAdapterTerminal::TimedOut),
        ProcessTerminal::Exited(status) if status.code() == Some(28) => {
            Err(LocalModelAdapterTerminal::TimedOut)
        }
        _ if bound_retired => Err(LocalModelAdapterTerminal::ResponseBoundExceeded),
        ProcessTerminal::Exited(status) if status.success() => {
            if observed_bytes > MAXIMUM_RESPONSE_BYTES as u64 {
                Err(LocalModelAdapterTerminal::ResponseBoundExceeded)
            } else {
                Ok(())
            }
        }
        ProcessTerminal::Exited(_) | ProcessTerminal::ProviderLost(_) => {
            Err(LocalModelAdapterTerminal::ProviderLost)
        }
    }
}

fn executable(path: &std::path::Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

#[cfg(test)]
#[path = "generation_transport_tests.rs"]
mod tests;

#[cfg(all(test, unix))]
#[path = "generation_test_support.rs"]
pub(super) mod test_support;
