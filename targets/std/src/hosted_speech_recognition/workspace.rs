//! One private, non-retained call workspace for a persistent provider.
use super::WhisperFailure;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(super) fn private_directory(path: &Path) -> Result<(), WhisperFailure> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(path)
        .map_err(|_| WhisperFailure::InvalidProvider)
}

pub(super) struct CallFiles {
    root: PathBuf,
}
impl CallFiles {
    pub(super) fn create(parent: &Path) -> Result<Self, WhisperFailure> {
        let root = parent.join("turn");
        // A preceding cleanup failure refuses another call; never read old
        // results or grow an unbounded sequence of abandoned directories.
        private_directory(&root)?;
        Ok(Self { root })
    }
    pub(super) fn input(&self) -> PathBuf {
        self.root.join("input.wav")
    }
    pub(super) fn output_base(&self) -> PathBuf {
        self.root.join("result")
    }
}
impl Drop for CallFiles {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const TRANSCRIPT_FORMATTING_BYTES: usize = 4096;
pub(super) const TRANSCRIPT_READ_BYTES: usize =
    transcript_extent_with_sentinel(conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u16);

pub(super) const fn transcript_extent_with_sentinel(text_limit: u16) -> usize {
    text_limit as usize + TRANSCRIPT_FORMATTING_BYTES + 1
}

pub(super) fn read_transcript<'a>(
    path: &Path,
    text_limit: u16,
    output: &'a mut [u8; TRANSCRIPT_READ_BYTES],
) -> Result<&'a str, WhisperFailure> {
    // Read one extra byte so a provider writing after the metadata check
    // cannot be mistaken for a complete transcript within the limit.
    let extent = transcript_extent_with_sentinel(text_limit);
    let maximum = extent - 1;
    let output = output
        .get_mut(..extent)
        .ok_or(WhisperFailure::TranscriptOverflow)?;
    let mut file = fs::File::open(path).map_err(|_| WhisperFailure::ReadFailed)?;
    let metadata = file.metadata().map_err(|_| WhisperFailure::ReadFailed)?;
    if !metadata.is_file() || metadata.len() > maximum as u64 {
        return Err(WhisperFailure::TranscriptOverflow);
    }
    let mut length = 0;
    loop {
        match file.read(&mut output[length..]) {
            Ok(0) => break,
            Ok(read) => length += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(WhisperFailure::ReadFailed),
        }
        if length > maximum {
            return Err(WhisperFailure::TranscriptOverflow);
        }
    }
    std::str::from_utf8(&output[..length]).map_err(|_| WhisperFailure::ReadFailed)
}

pub(super) fn write_wav<'a>(
    path: &Path,
    payload_len: u32,
    blocks: impl IntoIterator<Item = &'a [u8]>,
) -> Result<(), WhisperFailure> {
    let riff_len = payload_len
        .checked_add(36)
        .ok_or(WhisperFailure::AudioOverflow)?;
    let mut file = fs::File::create(path).map_err(|_| WhisperFailure::InvalidProvider)?;
    file.write_all(b"RIFF")
        .map_err(|_| WhisperFailure::InvalidProvider)?;
    file.write_all(&riff_len.to_le_bytes())
        .map_err(|_| WhisperFailure::InvalidProvider)?;
    file.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")
        .map_err(|_| WhisperFailure::InvalidProvider)?;
    file.write_all(&16_000_u32.to_le_bytes())
        .map_err(|_| WhisperFailure::InvalidProvider)?;
    file.write_all(&32_000_u32.to_le_bytes())
        .map_err(|_| WhisperFailure::InvalidProvider)?;
    file.write_all(&2_u16.to_le_bytes())
        .map_err(|_| WhisperFailure::InvalidProvider)?;
    file.write_all(&16_u16.to_le_bytes())
        .map_err(|_| WhisperFailure::InvalidProvider)?;
    file.write_all(b"data")
        .map_err(|_| WhisperFailure::InvalidProvider)?;
    file.write_all(&payload_len.to_le_bytes())
        .map_err(|_| WhisperFailure::InvalidProvider)?;
    let mut remaining = payload_len as usize;
    for block in blocks {
        remaining = remaining
            .checked_sub(block.len())
            .ok_or(WhisperFailure::AudioOverflow)?;
        file.write_all(block)
            .map_err(|_| WhisperFailure::InvalidProvider)?;
    }
    if remaining != 0 {
        return Err(WhisperFailure::InvalidPcm);
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn leftover_workspace_refuses_reuse_and_oversized_transcript_is_bounded() {
        let (root, _, _) = crate::hosted_speech_recognition::tests::fixture("#!/bin/sh\nexit 99\n");
        let turn = root.join("turn");
        private_directory(&turn).unwrap();
        let text = turn.join("result.txt");
        fs::write(&text, b"prior turn").unwrap();
        assert!(matches!(
            CallFiles::create(&root),
            Err(WhisperFailure::InvalidProvider)
        ));
        assert_eq!(fs::read(&text).unwrap(), b"prior turn");
        fs::File::create(&text)
            .unwrap()
            .set_len(1024 * 1024)
            .unwrap();
        assert_eq!(
            read_transcript(&text, 256, &mut [0; TRANSCRIPT_READ_BYTES]),
            Err(WhisperFailure::TranscriptOverflow)
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn transcript_uses_caller_storage_and_keeps_utf8_and_extent_checks() {
        let (root, _, _) = crate::hosted_speech_recognition::tests::fixture("#!/bin/sh\nexit 99\n");
        let text = root.join("result.txt");
        let mut output = [0; TRANSCRIPT_READ_BYTES];
        let exact = vec![b' '; 256 + TRANSCRIPT_FORMATTING_BYTES];
        fs::write(&text, &exact).unwrap();
        let probe = crate::allocation_probe::begin();
        let result = read_transcript(&text, 256, &mut output);
        assert_eq!(probe.finish_bytes(), 0);
        assert_eq!(result.unwrap().as_bytes(), exact);
        fs::write(&text, [0xff]).unwrap();
        assert_eq!(
            read_transcript(&text, 256, &mut output),
            Err(WhisperFailure::ReadFailed)
        );
        fs::write(&text, b"new turn").unwrap();
        assert_eq!(read_transcript(&text, 256, &mut output), Ok("new turn"));
        fs::remove_dir_all(root).unwrap();
    }
}
