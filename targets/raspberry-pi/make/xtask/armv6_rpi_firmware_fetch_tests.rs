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

fn request(mut stream: &TcpStream) -> bool {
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
    let request = std::str::from_utf8(&request[..length]).unwrap();
    let alternate = request.starts_with("GET /alternate HTTP/");
    assert!(alternate || request.starts_with("GET /primary HTTP/"));
    assert_eq!(
        request
            .lines()
            .any(|line| line.eq_ignore_ascii_case(RAW_MEDIA)),
        alternate,
        "only the alternate requests raw Contents API media"
    );
    alternate
}

fn respond(mut stream: TcpStream, status: u16, body: &[u8]) {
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
    primary: &'static [(u16, &'static [u8])],
    alternate: &'static [(u16, &'static [u8])],
    cached: Option<&[u8]>,
    expected_requests: (usize, usize),
    expected: Result<&[u8], &'static str>,
) {
    let dir = Scratch::new();
    let destination = dir.0.join(ASSET.name);
    if let Some(bytes) = cached {
        fs::write(&destination, bytes).unwrap();
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    let stopped = Arc::new(AtomicBool::new(false));
    let thread_stop = stopped.clone();
    let server = thread::spawn(move || {
        let mut requests = [0usize; 2];
        while !thread_stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let index = usize::from(request(&stream));
                    let replies = [primary, alternate][index];
                    let (status, body) = replies[requests[index].min(replies.len() - 1)];
                    requests[index] += 1;
                    respond(stream, status, body);
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("fixture accept failed: {error}"),
            }
        }
        (requests[0], requests[1])
    });
    let result = obtain(
        &format!("{root}/primary"),
        &format!("{root}/alternate"),
        &destination,
        ASSET,
    );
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

const GOOD: &[(u16, &[u8])] = &[(200, b"abc")];
const TRANSIENT: &[(u16, &[u8])] = &[(503, b"")];

#[test]
fn retries_transient_http_then_publishes_only_verified_bytes() {
    case(&[(503, b""), (200, b"abc")], GOOD, None, (2, 0), Ok(b"abc"));
}

#[test]
fn exhausted_primary_uses_bounded_alternate_and_verifies_identity() {
    case(TRANSIENT, GOOD, None, (3, 1), Ok(b"abc"));
    case(
        TRANSIENT,
        TRANSIENT,
        None,
        (3, 3),
        Err("firmware-fetch-failed"),
    );
    case(
        TRANSIENT,
        &[(404, b"")],
        None,
        (3, 1),
        Err("firmware-fetch-failed"),
    );
    case(
        TRANSIENT,
        &[(200, b"abd")],
        None,
        (3, 1),
        Err("firmware-invalid"),
    );
}

#[test]
fn permanent_http_errors_do_not_retry_or_fall_back() {
    case(
        &[(404, b"")],
        GOOD,
        None,
        (1, 0),
        Err("firmware-fetch-failed"),
    );
    case(
        &[(403, b"")],
        GOOD,
        None,
        (1, 0),
        Err("firmware-fetch-failed"),
    );
}

#[test]
fn successful_transfer_with_wrong_identity_is_not_retried_or_published() {
    case(
        &[(200, b"abd")],
        GOOD,
        None,
        (1, 0),
        Err("firmware-invalid"),
    );
    case(&[(200, b"ab")], GOOD, None, (1, 0), Err("firmware-invalid"));
    case(
        &[(200, b"abcd")],
        GOOD,
        None,
        (1, 0),
        Err("firmware-fetch-failed"),
    );
}

#[test]
fn cached_identity_is_checked_without_network_or_replacement() {
    case(GOOD, GOOD, Some(b"abc"), (0, 0), Ok(b"abc"));
    case(GOOD, GOOD, Some(b"abd"), (0, 0), Err("firmware-invalid"));
}

#[test]
fn actual_local_output_failure_is_terminal() {
    let dir = Scratch::new();
    let destination = dir.0.join(ASSET.name);
    let staging = destination.with_extension(format!("download-{}", std::process::id()));
    // A pre-existing stage cannot be clobbered or cause any network
    // request. Use deliberately unusable URLs, but inspect the exact
    // local refusal and the unchanged competing stage bytes.
    fs::write(&staging, b"other owner").unwrap();
    let error = obtain(
        "http://127.0.0.1:0/primary",
        "http://127.0.0.1:0/alternate",
        &destination,
        ASSET,
    )
    .unwrap_err();
    assert_eq!(error.reason, "firmware-cache-unavailable");
    assert_eq!(fs::read(&staging).unwrap(), b"other owner");
    assert!(!destination.exists());

    // The transport itself must also classify a real local write
    // refusal as terminal, even with a successful HTTP response.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/primary", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    assert!(!request(&stream));
                    respond(stream, 200, b"abc");
                    return;
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    assert!(std::time::Instant::now() < until, "curl did not connect");
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("fixture accept failed: {error}"),
            }
        }
    });
    let local_directory = dir.0.join("not-a-file");
    fs::create_dir(&local_directory).unwrap();
    let failure = download(&url, false, &local_directory, ASSET).unwrap_err();
    server.join().unwrap();
    assert_eq!(failure.error.reason, "firmware-fetch-failed");
    assert!(failure.error.detail.contains("exit status: 23 HTTP 200"));
    assert!(!failure.transient);
    assert!(local_directory.is_dir());
}

#[test]
fn fallback_classification_is_fail_closed() {
    assert!(transient_failure(Some(28), Some(0)));
    assert!(transient_failure(Some(28), Some(200)));
    assert!(transient_failure(Some(22), Some(503)));
    for (exit, http) in [
        (Some(22), Some(404)),
        (Some(28), Some(404)),
        (Some(63), Some(503)),
        (Some(23), Some(503)),
        (Some(23), Some(200)),
        (Some(60), Some(0)),
        (Some(22), None),
        (Some(28), None),
        (None, Some(503)),
    ] {
        assert!(!transient_failure(exit, http));
    }
}
