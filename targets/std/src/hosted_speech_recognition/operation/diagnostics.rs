//! Count unretained provider stderr up to its admitted extent.
use super::WhisperFailure;
use std::{io::Read, process::ChildStderr};

const MAXIMUM_DIAGNOSTIC_BYTES: usize = 8 * 1024;

#[cfg(target_os = "linux")]
pub(super) struct Diagnostics {
    pipe: Option<ChildStderr>,
    bytes: usize,
}

#[cfg(target_os = "linux")]
impl Diagnostics {
    pub(super) fn prepare(pipe: ChildStderr) -> Result<Self, WhisperFailure> {
        use std::os::fd::AsRawFd;
        let fd = pipe.as_raw_fd();
        // SAFETY: the owned pipe keeps fd valid for both fcntl calls. Only its
        // read end changes mode, so the provider's write semantics are intact.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(WhisperFailure::ReadFailed);
        }
        Ok(Self {
            pipe: Some(pipe),
            bytes: 0,
        })
    }

    pub(super) fn poll(&mut self) -> Result<Option<usize>, WhisperFailure> {
        let Some(pipe) = self.pipe.as_mut() else {
            return Ok(Some(self.bytes));
        };
        let mut scratch = [0; 1024];
        // Yield after a fixed number of reads even if the provider keeps writing.
        for _ in 0..8 {
            let remaining = MAXIMUM_DIAGNOSTIC_BYTES + 1 - self.bytes;
            let read = scratch.len().min(remaining);
            match pipe.read(&mut scratch[..read]) {
                Ok(0) => {
                    self.pipe.take();
                    return Ok(Some(self.bytes));
                }
                Ok(bytes) => self.bytes += bytes,
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    return Ok(None)
                }
                Err(_) => return Err(WhisperFailure::ReadFailed),
            }
            if self.bytes > MAXIMUM_DIAGNOSTIC_BYTES {
                return Err(WhisperFailure::DiagnosticOverflow);
            }
        }
        Ok(None)
    }
}

#[cfg(not(target_os = "linux"))]
type Reader = std::thread::JoinHandle<Result<usize, WhisperFailure>>;

#[cfg(not(target_os = "linux"))]
pub(super) struct Diagnostics {
    reader: Option<Reader>,
    bytes: Option<usize>,
}

#[cfg(not(target_os = "linux"))]
impl Diagnostics {
    pub(super) fn prepare(pipe: ChildStderr) -> Result<Self, WhisperFailure> {
        let reader = std::thread::Builder::new()
            .spawn(move || {
                let count = std::io::copy(
                    &mut pipe.take((MAXIMUM_DIAGNOSTIC_BYTES + 1) as u64),
                    &mut std::io::sink(),
                )
                .map_err(|_| WhisperFailure::ReadFailed)? as usize;
                if count > MAXIMUM_DIAGNOSTIC_BYTES {
                    return Err(WhisperFailure::DiagnosticOverflow);
                }
                Ok(count)
            })
            .map_err(|_| WhisperFailure::ReadFailed)?;
        Ok(Self {
            reader: Some(reader),
            bytes: None,
        })
    }

    pub(super) fn poll(&mut self) -> Result<Option<usize>, WhisperFailure> {
        if self.reader.as_ref().is_some_and(Reader::is_finished) {
            let reader = self.reader.take().expect("finished diagnostic reader");
            self.bytes = Some(reader.join().map_err(|_| WhisperFailure::ReadFailed)??);
        }
        Ok(self.bytes)
    }
}

#[cfg(not(target_os = "linux"))]
impl Drop for Diagnostics {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}
