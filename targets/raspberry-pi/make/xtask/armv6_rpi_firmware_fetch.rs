//! Acquire only the immutable firmware asset; a transient transport failure
//! may retry, but a downloaded or cached identity failure never does.
use super::{refusal, sha256_file, ConduitosError, FirmwareAsset};
use std::{fs, io::ErrorKind, path::Path, process::Command};

const RAW_MEDIA: &str = "Accept: application/vnd.github.raw+json";

struct FetchFailure {
    error: ConduitosError,
    transient: bool,
}

impl FetchFailure {
    fn permanent(error: ConduitosError) -> Self {
        Self {
            error,
            transient: false,
        }
    }
}

// Curl's standard retry statuses. Assess only the terminal attempt after
// Curl's bounded retry policy; never classify unknown exit codes as transient.
fn transient_failure(exit: Option<i32>, http: Option<u16>) -> bool {
    let transient_http = matches!(http, Some(408 | 429 | 500 | 502 | 503 | 504 | 522 | 524));
    match exit {
        Some(22) => transient_http,
        // Timeout before a response or during an eligible response. In
        // particular, a terminal permanent HTTP status cannot select another
        // endpoint even if a transport error is reported.
        Some(28) => transient_http || matches!(http, Some(0 | 200..=299)),
        _ => false,
    }
}

pub(super) fn obtain(
    url: &str,
    alternate: &str,
    destination: &Path,
    asset: FirmwareAsset,
) -> Result<(), ConduitosError> {
    if cached(destination, asset)? {
        return Ok(());
    }
    match fetch(url, false, destination, asset) {
        Ok(()) => Ok(()),
        Err(failure) if failure.transient => {
            if cached(destination, asset)? {
                return Ok(());
            }
            eprintln!(
                "Raspberry Pi firmware {}: {}; trying pinned Contents API raw media",
                asset.name, failure.error
            );
            fetch(alternate, true, destination, asset).map_err(|failure| failure.error)
        }
        Err(failure) => Err(failure.error),
    }
}

fn cached(destination: &Path, asset: FirmwareAsset) -> Result<bool, ConduitosError> {
    match fs::symlink_metadata(destination) {
        Ok(_) => {
            verify(destination, asset)?;
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(refusal("firmware-cache-unavailable", error)),
    }
}

fn fetch(
    url: &str,
    raw_media: bool,
    destination: &Path,
    asset: FirmwareAsset,
) -> Result<(), FetchFailure> {
    // Each endpoint starts with its own exclusive empty stage. No partial
    // response, invalid identity, or failed cleanup can reach another fetch.
    let staging = destination.with_extension(format!("download-{}", std::process::id()));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)
        .map_err(|error| FetchFailure::permanent(refusal("firmware-cache-unavailable", error)))?;
    let result = (|| {
        download(url, raw_media, &staging, asset)?;
        verify(&staging, asset).map_err(FetchFailure::permanent)?;
        match fs::hard_link(&staging, destination) {
            Ok(()) => Ok(()),
            // Another process may already have published this immutable asset.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                verify(destination, asset).map_err(FetchFailure::permanent)
            }
            Err(error) => Err(FetchFailure::permanent(refusal(
                "firmware-cache-unavailable",
                error,
            ))),
        }
    })();
    // Curl may have removed its failed output already. If we cannot retire
    // the stage, fail closed rather than trying a second source.
    match fs::remove_file(&staging) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(FetchFailure::permanent(refusal(
                "firmware-cache-unavailable",
                error,
            )));
        }
    }
    result
}

fn download(
    url: &str,
    raw_media: bool,
    staging: &Path,
    asset: FirmwareAsset,
) -> Result<(), FetchFailure> {
    // Retry only Curl's standard transient conditions; do not retry permanent
    // HTTP, output-size, certificate, or local errors. Both endpoints have
    // exactly the same transfer and retry bounds. No credentials are sent.
    let mut command = Command::new("curl");
    command
        .args([
            "--disable",
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--remove-on-error",
            "--proto-redir",
            "=https",
            "--retry",
            "2",
            "--retry-max-time",
            "60",
            "--connect-timeout",
            "15",
            "--max-time",
            "60",
            "--max-filesize",
        ])
        .arg(asset.bytes.to_string());
    if raw_media {
        command.args(["--header", RAW_MEDIA]);
    }
    // Output body goes only to the stage; stdout carries the terminal HTTP
    // code, not a parsed human-readable error. A non-HTTP/unknown result
    // cannot accidentally trigger fallback.
    let output = command
        .args(["--write-out", "%{http_code}", "--output"])
        .arg(staging)
        .arg(url)
        .output()
        .map_err(|error| FetchFailure::permanent(refusal("firmware-fetch-failed", error)))?;
    if output.status.success() {
        return Ok(());
    }
    let http = std::str::from_utf8(&output.stdout)
        .ok()
        .filter(|code| code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|code| code.parse().ok());
    Err(FetchFailure {
        transient: transient_failure(output.status.code(), http),
        error: refusal(
            "firmware-fetch-failed",
            format!(
                "{}: {} HTTP {}; {}",
                asset.name,
                output.status,
                http.map_or_else(|| "unknown".into(), |code| format!("{code:03}")),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ),
    })
}

fn verify(path: &Path, asset: FirmwareAsset) -> Result<(), ConduitosError> {
    // Reject special files and wrong-length assets before hashing. No failed
    // integrity check can trigger another transfer.
    let metadata =
        fs::symlink_metadata(path).map_err(|error| refusal("firmware-invalid", error))?;
    if !metadata.is_file() || metadata.len() != asset.bytes {
        return Err(refusal(
            "firmware-invalid",
            format!(
                "{}: regular file={} bytes={}; expected bytes={}",
                asset.name,
                metadata.is_file(),
                metadata.len(),
                asset.bytes
            ),
        ));
    }
    let digest = sha256_file(path)?;
    if digest != asset.sha256 {
        return Err(refusal(
            "firmware-invalid",
            format!(
                "{}: bytes={} sha256={digest}; expected bytes={} sha256={}",
                asset.name,
                metadata.len(),
                asset.bytes,
                asset.sha256
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "armv6_rpi_firmware_fetch_tests.rs"]
mod tests;
