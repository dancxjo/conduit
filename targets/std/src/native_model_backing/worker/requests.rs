//! One in-flight native inference. No next request is read until the parent
//! acknowledges the current result, including the final call of a grant.
use super::{protocol, NativeBackingRefusal as R};
use std::io::{Read, Write};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum End {
    Exhausted,
    Stop,
    AllocationProbe,
    BadFrame,
    BadAck,
}

pub(super) struct Limits {
    pub calls: u16,
    pub bounded: bool,
    pub maximum_bytes: usize,
}

pub(super) fn serve<T: ?Sized>(
    input: &mut impl Read,
    output: &mut impl Write,
    request: &mut [u8],
    limits: Limits,
    storage: &mut T,
    mut infer: impl for<'a> FnMut(&'a mut T, &[u8]) -> Result<&'a [u8], R>,
) -> Result<End, R> {
    if request.is_empty() || limits.maximum_bytes == 0 || limits.calls == 0 {
        return Err(R::UnsupportedProfile);
    }
    for sequence in 1..=u32::from(limits.calls) {
        input.read_exact(request).map_err(|_| R::Io)?;
        match request[0] {
            0 => return Ok(End::Stop),
            2 => return Ok(End::AllocationProbe),
            _ => {}
        }
        let Ok(body) = protocol::request::payload(request, sequence) else {
            return Ok(End::BadFrame);
        };
        let result = infer(storage, body)?;
        if result.is_empty()
            || result.len() > limits.maximum_bytes
            || (!limits.bounded && result.len() != limits.maximum_bytes)
        {
            return Err(R::InvalidOutput);
        }
        protocol::reply::send(output, sequence, result, limits.bounded)?;
        let mut ack = [0];
        input.read_exact(&mut ack).map_err(|_| R::Io)?;
        if ack != *b"C" {
            return Ok(End::BadAck);
        }
    }
    Ok(End::Exhausted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(sequence: u32, ack: u8) -> Vec<u8> {
        let mut frame = protocol::request::prepare(1).unwrap();
        protocol::request::encode(&mut frame, sequence, |_| Ok(())).unwrap();
        frame.push(ack);
        frame
    }

    #[test]
    fn admission_and_ack_bound_dispatch_even_with_a_queued_successor() {
        for (sequence, ack, end, calls) in [
            (2, b'C', End::BadFrame, 0),
            (1, b'X', End::BadAck, 1),
            (1, b'C', End::Exhausted, 2),
        ] {
            let queued = [frame(sequence, ack), frame(2, b'C'), frame(3, b'C')].concat();
            let mut input = queued.as_slice();
            let mut output = Vec::new();
            let mut ran = 0;
            let result = serve(
                &mut input,
                &mut output,
                &mut [0; 6],
                Limits {
                    calls: 2,
                    bounded: true,
                    maximum_bytes: 8,
                },
                &mut [0u8; 8],
                |slot, _| {
                    ran += 1;
                    Ok(&slot[..4])
                },
            );
            assert_eq!(result.unwrap(), end);
            assert_eq!(ran, calls);
            assert_eq!(output.len(), calls * 12);
            assert_eq!(input.len(), [15, 14, 7][calls]);
        }
    }

    #[test]
    fn invalid_extent_emits_no_header_and_consumes_no_ack() {
        for (bounded, length) in [(true, 0), (true, 9), (false, 4)] {
            let bytes = frame(1, b'C');
            let mut input = bytes.as_slice();
            let mut output = Vec::new();
            let result = serve(
                &mut input,
                &mut output,
                &mut [0; 6],
                Limits {
                    calls: 1,
                    bounded,
                    maximum_bytes: 8,
                },
                &mut [0u8; 9],
                |slot, _| Ok(&slot[..length]),
            );
            assert!(matches!(result, Err(R::InvalidOutput)));
            assert!(output.is_empty());
            assert_eq!(input, b"C");
        }
    }
}
