use super::*;
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn polling_yields_while_the_provider_is_busy() {
    let mut child = spawn(
        Command::new("sh")
            .args(["-c", "read line; printf diagnostic >&2"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped()),
    )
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
    let child = spawn(Command::new("sleep").arg("60").stderr(Stdio::piped())).unwrap();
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

#[test]
fn dropping_the_provider_closes_pipes_held_by_its_descendants() {
    use std::io::{BufRead, BufReader, Read};

    let mut child = spawn(
        Command::new("sh")
            .args(["-c", "sleep 60 & printf 'ready\\n'; wait"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let process = WhisperProcess::prepare(child).unwrap();
    let mut ready = String::new();
    output.read_line(&mut ready).unwrap();
    assert_eq!(ready, "ready\n");
    crate::hosted_process::prepare_pipe(output.get_ref()).unwrap();
    drop(process);

    let started = Instant::now();
    let mut byte = [0];
    loop {
        match output.read(&mut byte) {
            Ok(0) => break,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(started.elapsed() < Duration::from_secs(3));
                std::thread::sleep(Duration::from_millis(1));
            }
            result => panic!("unexpected descendant pipe read: {result:?}"),
        }
    }
}
