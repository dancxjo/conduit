//! The selected layout supplies the storage ceiling. Bounded replies report
//! their actual extent within that storage. Only the isolated worker writes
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

/// Send only active payload bytes. Fixed results keep their original header.
pub(in crate::native_model_backing) fn send(
    output: &mut impl Write,
    sequence: u32,
    payload: &[u8],
    bounded: bool,
) -> Result<(), R> {
    let mut first = [0; 64];
    if payload.is_empty() {
        return Err(R::Protocol);
    }
    first[..HEADER].copy_from_slice(&sequence.to_le_bytes());
    let header = if bounded {
        let count = u32::try_from(payload.len()).map_err(|_| R::Capacity)?;
        first[HEADER..BOUNDED_HEADER].copy_from_slice(&count.to_le_bytes());
        BOUNDED_HEADER
    } else {
        HEADER
    };
    let prefix = payload.len().min(first.len() - header);
    first[header..header + prefix].copy_from_slice(&payload[..prefix]);
    output
        .write_all(&first[..header + prefix])
        .map_err(|_| R::Io)?;
    for chunk in payload[prefix..].chunks(CHUNK) {
        output.write_all(chunk).map_err(|_| R::Io)?;
    }
    output.flush().map_err(|_| R::Io)
}

pub(in crate::native_model_backing) const BOUNDED_HEADER: usize = HEADER + 4;

/// Read at most one chunk. Never size storage from the peer or read into
/// another reply. Validate the extent before reading any payload bytes.
pub(in crate::native_model_backing) fn poll_bounded(
    input: &mut impl Read,
    sequence: [u8; HEADER],
    frame: &mut [u8],
    received: &mut usize,
    element_bytes: usize,
) -> Result<bool, R> {
    let header_phase = *received < BOUNDED_HEADER;
    if header_phase {
        let header = frame.get_mut(..BOUNDED_HEADER).ok_or(R::Protocol)?;
        if !poll(input, sequence, header, received)? {
            return Ok(false);
        }
    }
    let length = frame.get(HEADER..BOUNDED_HEADER).ok_or(R::Protocol)?;
    let bytes = u32::from_le_bytes(length.try_into().unwrap()) as usize;
    if bytes == 0 || element_bytes == 0 || !bytes.is_multiple_of(element_bytes) {
        return Err(R::InvalidOutput);
    }
    let end = BOUNDED_HEADER.checked_add(bytes).ok_or(R::InvalidOutput)?;
    let active = frame.get_mut(..end).ok_or(R::InvalidOutput)?;
    if header_phase {
        return Ok(false);
    }
    poll(input, sequence, active, received)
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
