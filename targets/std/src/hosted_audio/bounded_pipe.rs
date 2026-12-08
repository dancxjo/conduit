//! Time-limited writes to a nonblocking playback pipe.
use super::PlaybackFailure;
use std::{
    io::Write,
    time::{Duration, Instant},
};

pub(super) const WRITE_LIMIT: Duration = Duration::from_millis(100);
const WAIT_SLICE: Duration = Duration::from_millis(1);

pub(super) fn write_frame(
    pipe: &mut impl Write,
    mut input: &[u8],
    limit: Duration,
) -> Result<(), PlaybackFailure> {
    let start = Instant::now();
    while !input.is_empty() {
        let remaining = limit.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Err(PlaybackFailure::WriteTimedOut);
        }
        match pipe.write(input) {
            Ok(0) => return Err(PlaybackFailure::WriteFailed),
            Ok(written) => input = &input[written..],
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(WAIT_SLICE.min(remaining));
            }
            Err(_) => return Err(PlaybackFailure::WriteFailed),
        }
    }
    Ok(())
}

pub(super) const DRAIN_LIMIT: Duration = Duration::from_millis(2500);
pub(super) const CLOSE_LIMIT: Duration = Duration::from_millis(250);

pub(super) fn drain_child(
    child: &mut std::process::Child,
    limit: Duration,
) -> Result<std::process::ExitStatus, PlaybackFailure> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(PlaybackFailure::DrainFailed),
        }
        let remaining = limit.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Err(PlaybackFailure::DrainTimedOut);
        }
        std::thread::sleep(WAIT_SLICE.min(remaining));
    }
}

pub(super) fn stop_child(child: &mut std::process::Child) -> Result<(), PlaybackFailure> {
    if child
        .try_wait()
        .map_err(|_| PlaybackFailure::CloseFailed)?
        .is_some()
    {
        return Ok(());
    }
    crate::hosted_process::terminate(child);
    drain_child(child, CLOSE_LIMIT)
        .map(|_| ())
        .map_err(|failure| match failure {
            PlaybackFailure::DrainTimedOut => PlaybackFailure::CloseTimedOut,
            _ => PlaybackFailure::CloseFailed,
        })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{io::Read, os::unix::net::UnixStream};

    #[test]
    fn checked_drain_times_out_without_losing_child_custody() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("10")
            .spawn()
            .unwrap();
        let outcome = drain_child(&mut child, Duration::from_millis(10));
        let live = child.try_wait().unwrap().is_none();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(outcome, Err(PlaybackFailure::DrainTimedOut));
        assert!(live);
    }

    #[test]
    fn blocked_pipe_times_out_and_another_write_can_make_progress_after_drain() {
        let (mut writer, mut reader) = UnixStream::pair().unwrap();
        writer.set_nonblocking(true).unwrap();
        reader.set_nonblocking(true).unwrap();
        let block = [7; 1024];
        while writer.write(&block).is_ok() {}
        assert_eq!(
            write_frame(&mut writer, &block, Duration::from_millis(10)),
            Err(PlaybackFailure::WriteTimedOut)
        );
        let mut drained = [0; 4096];
        while reader.read(&mut drained).is_ok() {}
        let probe = crate::allocation_probe::begin();
        write_frame(&mut writer, &block, WRITE_LIMIT).unwrap();
        assert_eq!(probe.finish(), 0);
        let mut received = [0; 1024];
        reader.read_exact(&mut received).unwrap();
        assert_eq!(received, block);
    }
}
