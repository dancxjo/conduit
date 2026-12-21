//! The selected layout supplies the frame extent. The peer supplies no
//! length, allocation size or retry policy. Only the isolated worker writes
//! synchronously. The supervisor performs at most one read per poll.
use super::NativeBackingRefusal as R;
use std::io::{self, Read, Write};

const HEADER: usize = 4;
const CHUNK: usize = 4096;

/// Only trusted layout metadata supplies this bound, before worker launch.
pub(in crate::native_model_backing) fn prepare(wire_bytes: usize) -> Result<Vec<u8>, R> {
    if wire_bytes == 0 {
        return Err(R::UnsupportedProfile);
    }
    let bytes = HEADER.checked_add(wire_bytes).ok_or(R::Capacity)?;
    let mut frame = Vec::new();
    frame.try_reserve_exact(bytes).map_err(|_| R::Capacity)?;
    frame.resize(bytes, 0);
    Ok(frame)
}

/// Send the request identity, exact borrowed bytes and optional shape trailer.
/// Keep short replies in one write without a payload-sized stack allocation.
pub(in crate::native_model_backing) fn send(
    output: &mut impl Write,
    sequence: u32,
    payload: &[u8],
    trailer: &[u8],
) -> Result<(), R> {
    let mut first = [0; 64];
    if payload.is_empty() || trailer.len() > first.len() - HEADER {
        return Err(R::Protocol);
    }
    first[..HEADER].copy_from_slice(&sequence.to_le_bytes());
    let prefix = payload.len().min(first.len() - HEADER);
    first[HEADER..HEADER + prefix].copy_from_slice(&payload[..prefix]);
    let mut used = HEADER + prefix;
    let contiguous = prefix == payload.len() && trailer.len() <= first.len() - used;
    if contiguous {
        first[used..used + trailer.len()].copy_from_slice(trailer);
        used += trailer.len();
    }
    output.write_all(&first[..used]).map_err(|_| R::Io)?;
    for chunk in payload[prefix..].chunks(CHUNK) {
        output.write_all(chunk).map_err(|_| R::Io)?;
    }
    if !contiguous {
        output.write_all(trailer).map_err(|_| R::Io)?;
    }
    output.flush().map_err(|_| R::Io)
}

/// The caller exclusively owns the prepared destination and cursor until
/// completion or revocation. No trailing bytes from a later frame are read.
pub(in crate::native_model_backing) fn poll(
    input: &mut impl Read,
    sequence: [u8; HEADER],
    frame: &mut [u8],
    received: &mut usize,
) -> Result<bool, R> {
    if frame.len() <= HEADER || *received >= frame.len() {
        return Err(R::Protocol);
    }
    let budget = CHUNK.min(frame.len() - *received);
    let slot = &mut frame[*received..][..budget];
    match input.read(slot) {
        Ok(0) => return Err(R::ProviderLost),
        Ok(n) if n <= budget => *received += n,
        Ok(_) => return Err(R::Protocol),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            return Ok(false)
        }
        Err(_) => return Err(R::Io),
    }
    if *received >= HEADER && frame[..HEADER] != sequence {
        return Err(R::Protocol);
    }
    Ok(*received == frame.len())
}

#[cfg(test)]
#[path = "reply_tests.rs"]
mod tests;
