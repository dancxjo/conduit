//! Recheck the admitted pair before every launch. One poll consumes at most
//! one read, so a large model cannot occupy a member turn for its entire scan.
use super::*;
use std::{io::Write, task::Poll};

#[derive(PartialEq)]
struct Stamp {
    len: u64,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Stamp {
    fn read(metadata: std::fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: metadata.len(),
            #[cfg(unix)]
            identity: (
                metadata.dev(),
                metadata.ino(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            ),
        }
    }
}

struct Source {
    file: File,
    initial: Stamp,
}

impl Source {
    fn open(path: &Path, maximum: u64) -> Result<Self, WhisperFailure> {
        let file =
            File::open(exact_file(path, maximum)?).map_err(|_| WhisperFailure::InvalidProvider)?;
        let metadata = file
            .metadata()
            .map_err(|_| WhisperFailure::InvalidProvider)?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > maximum {
            return Err(WhisperFailure::InvalidProvider);
        }
        Ok(Self {
            file,
            initial: Stamp::read(metadata),
        })
    }

    fn unchanged(&self, path: &Path) -> Result<(), WhisperFailure> {
        let current = path
            .metadata()
            .map_err(|_| WhisperFailure::ProviderChanged)?;
        if Stamp::read(current) != self.initial {
            return Err(WhisperFailure::ProviderChanged);
        }
        Ok(())
    }
}

pub(in crate::hosted_speech_recognition) struct Verification {
    executable: Source,
    model: Source,
    reading_model: bool,
    offset: u64,
    digest: Sha256,
}

const CHUNK: usize = 64 * 1024;

impl Verification {
    // Reserve the final read, digest comparison and both live path checks
    // for the ordinary launch poll, even when capture is much slower.
    #[cfg(unix)]
    pub(in crate::hosted_speech_recognition) fn at_final_read(&self) -> bool {
        self.reading_model && self.model.initial.len - self.offset <= CHUNK as u64
    }

    pub(in crate::hosted_speech_recognition) fn start(
        d: &WhisperDiscovery,
    ) -> Result<Self, WhisperFailure> {
        let executable = Source::open(&d.executable, MAXIMUM_EXECUTABLE_BYTES)?;
        let model = Source::open(&d.model, MAXIMUM_MODEL_BYTES)?;
        if !is_executable(&d.executable)? {
            return Err(WhisperFailure::InvalidProvider);
        }
        if model.initial.len != d.model_bytes {
            return Err(WhisperFailure::ProviderChanged);
        }
        Ok(Self {
            executable,
            model,
            reading_model: false,
            offset: 0,
            digest: Sha256::new(),
        })
    }

    pub(in crate::hosted_speech_recognition) fn poll(
        &mut self,
        d: &WhisperDiscovery,
    ) -> Result<Poll<()>, WhisperFailure> {
        let (source, expected) = if self.reading_model {
            (&mut self.model, &d.model_sha256)
        } else {
            (&mut self.executable, &d.executable_sha256)
        };
        let mut bytes = [0_u8; CHUNK];
        let count = source
            .file
            .read(&mut bytes)
            .map_err(|_| WhisperFailure::InvalidProvider)?;
        self.offset += count as u64;
        if self.offset > source.initial.len || (count == 0 && self.offset != source.initial.len) {
            return Err(WhisperFailure::ProviderChanged);
        }
        self.digest.update(&bytes[..count]);
        if self.offset < source.initial.len {
            return Ok(Poll::Pending);
        }
        let mut hex = [0_u8; 64];
        write!(hex.as_mut_slice(), "{:x}", self.digest.finalize_reset())
            .map_err(|_| WhisperFailure::InvalidProvider)?;
        if hex != expected.as_bytes() {
            return Err(WhisperFailure::ProviderChanged);
        }
        if !self.reading_model {
            self.reading_model = true;
            self.offset = 0;
            return Ok(Poll::Pending);
        }
        // Reject replacement of either path while the other file was being read.
        self.executable.unchanged(&d.executable)?;
        self.model.unchanged(&d.model)?;
        Ok(Poll::Ready(()))
    }
}
