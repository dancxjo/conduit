use super::*;
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn polling_yields_while_the_provider_is_busy() {
    let mut child = Command::new("sh")
        .args(["-c", "read line; printf diagnostic >&2"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut process = WhisperProcess::prepare(child).unwrap();
    let timeout = Duration::from_secs(3);
    assert_eq!(process.poll(timeout, false), Ok(Poll::Pending));
    input.write_all(b"finish\n").unwrap();
    loop {
        match process.poll(timeout, false).unwrap() {
            Poll::Pending => std::thread::yield_now(),
            Poll::Ready(bytes) => {
                assert_eq!(bytes, b"diagnostic".len());
                break;
            }
        }
    }
}

#[test]
fn cancellation_returns_before_reaping_the_child() {
    let child = Command::new("sleep")
        .arg("60")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut process = WhisperProcess::prepare(child).unwrap();
    assert_eq!(
        process.poll(Duration::from_secs(3), true),
        Err(WhisperFailure::Cancelled)
    );
    let child_id = process.child.id();
    drop(process);
    #[cfg(target_os = "linux")]
    assert!(!std::path::Path::new(&format!("/proc/{child_id}")).exists());
}
