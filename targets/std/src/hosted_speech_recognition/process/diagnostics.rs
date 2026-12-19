//! Count unretained provider stderr up to its admitted extent.
use super::WhisperFailure;
use std::{io::Read, process::ChildStderr};

const MAXIMUM_DIAGNOSTIC_BYTES: usize = 8 * 1024;

pub(super) struct Diagnostics {
    pipe: Option<ChildStderr>,
    bytes: usize,
}

impl Diagnostics {
    pub(super) fn prepare(pipe: ChildStderr) -> Result<Self, WhisperFailure> {
        if !cfg!(any(unix, windows)) {
            return Err(WhisperFailure::ReadFailed);
        }
        crate::hosted_process::prepare_pipe(&pipe).map_err(|_| WhisperFailure::ReadFailed)?;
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
            #[cfg(windows)]
            if !crate::hosted_process::available(pipe).map_err(|_| WhisperFailure::ReadFailed)? {
                return Ok(None);
            }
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
                return Err(WhisperFailure::OutputOverflow);
            }
        }
        Ok(None)
    }
}
