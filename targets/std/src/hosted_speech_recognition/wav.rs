use super::WhisperFailure;
use std::{fs::File, io::Write, path::Path};

pub(super) fn write_wav<'audio>(
    path: &Path,
    payload: impl Iterator<Item = &'audio [u8]>,
    payload_bytes: usize,
) -> Result<(), WhisperFailure> {
    let payload_len = u32::try_from(payload_bytes).map_err(|_| WhisperFailure::AudioOverflow)?;
    let riff_len = payload_len
        .checked_add(36)
        .ok_or(WhisperFailure::AudioOverflow)?;
    let mut file = File::create(path).map_err(|_| WhisperFailure::InvalidProvider)?;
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
    for block in payload {
        file.write_all(block)
            .map_err(|_| WhisperFailure::InvalidProvider)?;
    }
    Ok(())
}
