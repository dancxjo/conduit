//! Acquire only the immutable firmware asset; a transient transport failure
//! may retry, but a downloaded or cached identity failure never does.
use super::{refusal, sha256_file, ConduitosError, FirmwareAsset};
use std::{fs, io::ErrorKind, path::Path, process::Command};

pub(super) fn obtain(
    url: &str,
    destination: &Path,
    asset: FirmwareAsset,
) -> Result<(), ConduitosError> {
    match fs::symlink_metadata(destination) {
        Ok(_) => return verify(destination, asset),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(refusal("firmware-cache-unavailable", error)),
    }
    // The final cache name is never an incomplete download. Stage exclusively
    // on the same filesystem and publish only verified bytes, without replacing
    // a concurrent cache entry.
    let staging = destination.with_extension(format!("download-{}", std::process::id()));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)
        .map_err(|error| refusal("firmware-cache-unavailable", error))?;
    let result = (|| {
        // Curl's standard retry policy handles timeout and transient HTTP
        // statuses (including 503), not arbitrary curl/HTTP errors. The
        // retry window bounds retry admission; each transfer is also bounded.
        // There is no retry around integrity verification or cache publication.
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
            .arg(asset.bytes.to_string())
            .arg("--output")
            .arg(&staging)
            .arg(url);
        super::run(&mut command, "firmware-fetch-failed")?;
        verify(&staging, asset)?;
        match fs::hard_link(&staging, destination) {
            Ok(()) => Ok(()),
            // Another process may already have published this immutable asset.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => verify(destination, asset),
            Err(error) => Err(refusal("firmware-cache-unavailable", error)),
        }
    })();
    // Curl may have removed its failed output already. Never discard a
    // successful/failed transfer's identity result in favor of another fetch.
    let cleanup = match fs::remove_file(&staging) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(refusal("firmware-cache-unavailable", error)),
    };
    result.and(cleanup)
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
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        path::PathBuf,
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc,
        },
        thread,
        time::Duration,
    };

    const ASSET: FirmwareAsset = FirmwareAsset::new(
        "firmware.bin",
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        3,
    );

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "conduit-rpi-firmware-fetch-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn respond(mut stream: TcpStream, status: u16, body: &[u8]) {
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut request = [0; 4096];
        let mut length = 0;
        while !request[..length].ends_with(b"\r\n\r\n") {
            let count = stream.read(&mut request[length..]).unwrap();
            assert!(count > 0);
            length += count;
            assert!(length < request.len());
        }
        assert!(request[..length].starts_with(b"GET /firmware.bin HTTP/"));
        write!(
            stream,
            "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
    }

    // Real curl transport to an isolated loopback server. No replacement
    // executable, mutable production URL override, or fabricated curl status.
    fn case(
        replies: &'static [(u16, &'static [u8])],
        cached: Option<&[u8]>,
        expected_requests: usize,
        expected: Result<&[u8], &'static str>,
    ) {
        let dir = Scratch::new();
        let destination = dir.0.join(ASSET.name);
        if let Some(bytes) = cached {
            fs::write(&destination, bytes).unwrap();
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/firmware.bin", listener.local_addr().unwrap());
        let stopped = Arc::new(AtomicBool::new(false));
        let thread_stop = stopped.clone();
        let server = thread::spawn(move || {
            let mut requests = 0;
            while !thread_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (status, body) = replies[requests.min(replies.len() - 1)];
                        requests += 1;
                        respond(stream, status, body);
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("fixture accept failed: {error}"),
                }
            }
            requests
        });
        let result = obtain(&url, &destination, ASSET);
        stopped.store(true, Ordering::Release);
        assert_eq!(server.join().unwrap(), expected_requests);
        match expected {
            Ok(bytes) => {
                result.unwrap();
                assert_eq!(fs::read(&destination).unwrap(), bytes);
            }
            Err(reason) => {
                assert_eq!(result.unwrap_err().reason, reason);
                if let Some(bytes) = cached {
                    assert_eq!(fs::read(&destination).unwrap(), bytes);
                } else {
                    assert!(!destination.exists());
                }
            }
        }
        assert_eq!(
            fs::read_dir(&dir.0).unwrap().count(),
            usize::from(destination.exists()),
            "staging must be retired on success and every handled refusal"
        );
    }

    #[test]
    fn retries_transient_http_then_publishes_only_verified_bytes() {
        case(&[(503, b""), (200, b"abc")], None, 2, Ok(b"abc"));
    }

    #[test]
    fn retries_are_finite_and_permanent_http_errors_do_not_retry() {
        case(&[(503, b"")], None, 3, Err("firmware-fetch-failed"));
        case(&[(404, b"")], None, 1, Err("firmware-fetch-failed"));
    }

    #[test]
    fn successful_transfer_with_wrong_identity_is_not_retried_or_published() {
        case(&[(200, b"abd")], None, 1, Err("firmware-invalid"));
        case(&[(200, b"ab")], None, 1, Err("firmware-invalid"));
        case(&[(200, b"abcd")], None, 1, Err("firmware-fetch-failed"));
    }

    #[test]
    fn cached_identity_is_checked_without_network_or_replacement() {
        case(&[(200, b"abc")], Some(b"abc"), 0, Ok(b"abc"));
        case(&[(200, b"abc")], Some(b"abd"), 0, Err("firmware-invalid"));
    }
}
