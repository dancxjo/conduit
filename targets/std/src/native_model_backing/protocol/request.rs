//! Fixed request envelopes are reserved before launch and worker sealing.
//! The peer supplies neither a length nor an allocation request.
use super::NativeBackingRefusal as R;
use std::io::{self, Write};

const HEADER: usize = 5;
const CHUNK: usize = 4096;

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

/// Stamp the inference header only after the complete payload was checked.
pub(in crate::native_model_backing) fn encode(
    frame: &mut [u8],
    sequence: u32,
    fill: impl FnOnce(&mut [u8]) -> Result<(), R>,
) -> Result<(), R> {
    if sequence == 0 || frame.len() <= HEADER {
        return Err(R::Protocol);
    }
    let (header, payload) = frame.split_at_mut(HEADER);
    fill(payload)?;
    header[0] = 1;
    header[1..].copy_from_slice(&sequence.to_le_bytes());
    Ok(())
}

pub(in crate::native_model_backing) fn payload(frame: &[u8], sequence: u32) -> Result<&[u8], R> {
    if sequence == 0
        || frame.len() <= HEADER
        || frame[0] != 1
        || frame[1..HEADER] != sequence.to_le_bytes()
    {
        return Err(R::Protocol);
    }
    Ok(&frame[HEADER..])
}

/// One bounded write per turn, including short and interrupted writes.
pub(in crate::native_model_backing) fn poll(
    output: &mut impl Write,
    frame: &[u8],
    sent: &mut usize,
) -> Result<bool, R> {
    if frame.len() <= HEADER || *sent >= frame.len() {
        return Err(R::Protocol);
    }
    let budget = CHUNK.min(frame.len() - *sent);
    match output.write(&frame[*sent..][..budget]) {
        Ok(0) => return Err(R::Io),
        Ok(n) if n <= budget => *sent += n,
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
    Ok(*sent == frame.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_request_survives_pressure_and_short_writes_without_losing_header_or_tail() {
        let mut frame = prepare(64_000).unwrap();
        for (i, byte) in frame.iter_mut().enumerate() {
            *byte = (i % 251) as u8;
        }
        let mut sent = 0;
        let mut sink = Vec::with_capacity(frame.len());
        assert!(!poll(&mut sink, &frame, &mut sent).unwrap());
        assert_eq!(sent, CHUNK);
        struct Pressure(io::ErrorKind);
        impl Write for Pressure {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(self.0.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                unreachable!()
            }
        }
        for kind in [io::ErrorKind::WouldBlock, io::ErrorKind::Interrupted] {
            assert!(!poll(&mut Pressure(kind), &frame, &mut sent).unwrap());
            assert_eq!(sent, CHUNK);
        }
        let mut short = [0; 17];
        assert!(!poll(&mut &mut short[..], &frame, &mut sent).unwrap());
        sink.extend_from_slice(&short);
        while !poll(&mut sink, &frame, &mut sent).unwrap() {}
        assert_eq!(sink, frame);
        assert_eq!(poll(&mut sink, &frame, &mut sent), Err(R::Protocol));
    }

    #[test]
    fn invalid_extents_and_closed_pipe_never_advance() {
        assert_eq!(prepare(0), Err(R::UnsupportedProfile));
        assert_eq!(prepare(usize::MAX), Err(R::Capacity));
        let mut sent = 0;
        assert_eq!(poll(&mut &mut [][..], &[0; 6], &mut sent), Err(R::Io));
        assert_eq!(sent, 0);
    }
}
