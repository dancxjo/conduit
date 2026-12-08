//! One bounded tensor payload exchange between a selected Host and its worker.
//! Payload interpretation belongs to the exact profile and its typed ports.

use super::NativeBackingRefusal as Refusal;
use std::io::{self, Read, Write};

const HEADER_BYTES: usize = 8;
const ABSOLUTE_PAYLOAD_LIMIT: usize = 512 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Request,
    Header,
    Payload,
    Ready,
    Retired,
}

/// Owns one request and one reply reservation. A caller must validate the
/// staged payload against the selected tensor profile before acknowledging it.
pub struct TensorExchange {
    phase: Phase,
    sequence: u32,
    request: Box<[u8]>,
    request_size: usize,
    reply: Box<[u8]>,
    reply_size: usize,
    header: [u8; HEADER_BYTES],
    cursor: usize,
}

impl TensorExchange {
    pub(super) fn fixed_backing_bytes(request_limit: usize, reply_limit: usize) -> Result<usize, Refusal> {
        let request_bytes = Self::request_storage_bytes(request_limit, reply_limit)?;
        request_bytes.checked_add(reply_limit).ok_or(Refusal::Capacity)
    }

    fn request_storage_bytes(request_limit: usize, reply_limit: usize) -> Result<usize, Refusal> {
        if request_limit == 0
            || reply_limit == 0
            || request_limit > ABSOLUTE_PAYLOAD_LIMIT
            || reply_limit > ABSOLUTE_PAYLOAD_LIMIT
        {
            return Err(Refusal::Capacity);
        }
        Ok(HEADER_BYTES + request_limit)
    }

    pub fn prepare(request_limit: usize, reply_limit: usize) -> Result<Self, Refusal> {
        let request_bytes = Self::request_storage_bytes(request_limit, reply_limit)?;
        Ok(Self {
            phase: Phase::Idle,
            sequence: 0,
            request: vec![0; request_bytes].into_boxed_slice(),
            request_size: 0,
            reply: vec![0; reply_limit].into_boxed_slice(),
            reply_size: 0,
            header: [0; HEADER_BYTES],
            cursor: 0,
        })
    }

    pub fn begin(&mut self, sequence: u32, payload: &[u8]) -> Result<(), Refusal> {
        if self.phase != Phase::Idle || sequence == 0 || sequence <= self.sequence {
            return Err(Refusal::Protocol);
        }
        if payload.is_empty() || payload.len() > self.request.len() - HEADER_BYTES {
            return Err(Refusal::InvalidInput);
        }
        self.sequence = sequence;
        self.request_size = HEADER_BYTES + payload.len();
        self.request[..HEADER_BYTES].copy_from_slice(&header(sequence, payload.len()));
        self.request[HEADER_BYTES..self.request_size].copy_from_slice(payload);
        self.cursor = 0;
        self.phase = Phase::Request;
        Ok(())
    }

    /// One nonblocking transport operation per poll.
    pub fn poll(
        &mut self,
        request: &mut impl Write,
        reply: &mut impl Read,
    ) -> Result<bool, Refusal> {
        let result = self.advance(request, reply);
        if result.is_err() {
            self.retire();
        }
        result
    }

    fn advance(
        &mut self,
        request: &mut impl Write,
        reply: &mut impl Read,
    ) -> Result<bool, Refusal> {
        match self.phase {
            Phase::Request => {
                if write_part(
                    request,
                    &self.request[..self.request_size],
                    &mut self.cursor,
                )? {
                    self.phase = Phase::Header;
                    self.cursor = 0;
                }
            }
            Phase::Header => {
                if read_part(reply, &mut self.header, &mut self.cursor)? {
                    self.reply_size = payload_length(self.header, self.sequence, self.reply.len())
                        .map_err(|error| match error {
                            Refusal::Capacity => Refusal::InvalidOutput,
                            other => other,
                        })?;
                    self.phase = Phase::Payload;
                    self.cursor = 0;
                }
            }
            Phase::Payload => {
                if read_part(reply, &mut self.reply[..self.reply_size], &mut self.cursor)? {
                    self.phase = Phase::Ready;
                }
            }
            Phase::Ready => {}
            _ => return Err(Refusal::Protocol),
        }
        Ok(self.phase == Phase::Ready)
    }

    pub fn staged(&self) -> Option<&[u8]> {
        (self.phase == Phase::Ready).then(|| &self.reply[..self.reply_size])
    }

    /// Commit only after validation and an acknowledged write. A blocked ACK
    /// keeps the exact pending reply and cannot admit another request.
    pub fn acknowledge(
        &mut self,
        sequence: u32,
        request: &mut impl Write,
    ) -> Result<bool, Refusal> {
        if self.phase != Phase::Ready || self.sequence != sequence {
            return Err(Refusal::Protocol);
        }
        let mut cursor = 0;
        match write_part(request, b"C", &mut cursor) {
            Ok(false) => Ok(false),
            Ok(true) => {
                self.phase = Phase::Idle;
                self.reply_size = 0;
                Ok(true)
            }
            Err(error) => {
                self.retire();
                Err(error)
            }
        }
    }

    pub fn retire(&mut self) {
        self.phase = Phase::Retired;
        self.request_size = 0;
        self.reply_size = 0;
    }
}

/// Worker-side request decoding into profile-owned, fixed storage.
pub fn read_tensor_payload<'a>(
    reader: &mut impl Read,
    sequence: u32,
    buffer: &'a mut [u8],
) -> Result<&'a [u8], Refusal> {
    let mut encoded = [0; HEADER_BYTES];
    reader.read_exact(&mut encoded).map_err(|_| Refusal::Io)?;
    let length = payload_length(encoded, sequence, buffer.len().min(ABSOLUTE_PAYLOAD_LIMIT))?;
    reader
        .read_exact(&mut buffer[..length])
        .map_err(|_| Refusal::Io)?;
    Ok(&buffer[..length])
}

pub fn write_tensor_payload(
    writer: &mut impl Write,
    sequence: u32,
    payload: &[u8],
    limit: usize,
) -> Result<(), Refusal> {
    if sequence == 0 {
        return Err(Refusal::Protocol);
    }
    if payload.is_empty() || payload.len() > limit.min(ABSOLUTE_PAYLOAD_LIMIT) {
        return Err(Refusal::Capacity);
    }
    writer
        .write_all(&header(sequence, payload.len()))
        .and_then(|()| writer.write_all(payload))
        .map_err(|_| Refusal::Io)
}

fn header(sequence: u32, length: usize) -> [u8; HEADER_BYTES] {
    let mut encoded = [0; HEADER_BYTES];
    encoded[..4].copy_from_slice(&sequence.to_le_bytes());
    encoded[4..].copy_from_slice(&(length as u32).to_le_bytes());
    encoded
}

fn payload_length(
    encoded: [u8; HEADER_BYTES],
    sequence: u32,
    limit: usize,
) -> Result<usize, Refusal> {
    if sequence == 0 || encoded[..4] != sequence.to_le_bytes() {
        return Err(Refusal::Protocol);
    }
    let length = u32::from_le_bytes(encoded[4..].try_into().expect("fixed wire header")) as usize;
    if length == 0 || length > limit {
        return Err(Refusal::Capacity);
    }
    Ok(length)
}

pub(super) fn write_part(
    writer: &mut impl Write,
    bytes: &[u8],
    offset: &mut usize,
) -> Result<bool, Refusal> {
    match writer.write(&bytes[*offset..]) {
        Ok(0) => Err(Refusal::Io),
        Ok(length) => {
            *offset += length;
            Ok(*offset == bytes.len())
        }
        Err(error) if pending(&error) => Ok(false),
        Err(_) => Err(Refusal::Io),
    }
}

pub(super) fn read_part(
    reader: &mut impl Read,
    bytes: &mut [u8],
    offset: &mut usize,
) -> Result<bool, Refusal> {
    let result = reader.read(&mut bytes[*offset..]);
    match result {
        Ok(0) => Err(Refusal::ProviderLost),
        Ok(length) => {
            *offset += length;
            Ok(*offset == bytes.len())
        }
        Err(error) if pending(&error) => Ok(false),
        Err(_) => Err(Refusal::Io),
    }
}

fn pending(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fragmented<T>(T, usize);
    impl<T: Read> Read for Fragmented<T> {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            let capacity = self.1.min(bytes.len());
            self.0.read(&mut bytes[..capacity])
        }
    }

    #[test]
    fn large_fragmented_payload_requires_exact_acknowledgment() {
        let waveform = vec![7; 119_808];
        let mut frame = Vec::new();
        write_tensor_payload(&mut frame, 1, &waveform, 352_800).unwrap();
        let mut feeder = Fragmented(frame.as_slice(), 13);
        let mut request = Vec::new();
        let inputs = [11, 9, 7];
        let mut exchange = TensorExchange::prepare(4096, 352_800).unwrap();
        exchange.begin(1, &inputs).unwrap();
        assert_eq!(exchange.begin(2, &inputs), Err(Refusal::Protocol));
        while !exchange.poll(&mut request, &mut feeder).unwrap() {
            assert!(exchange.staged().is_none());
        }
        assert_eq!(exchange.staged(), Some(waveform.as_slice()));
        assert_eq!(
            exchange.acknowledge(2, &mut request),
            Err(Refusal::Protocol)
        );
        assert!(exchange.acknowledge(1, &mut request).unwrap());
        assert!(exchange.staged().is_none());
        assert_eq!(exchange.begin(1, &inputs), Err(Refusal::Protocol));
        exchange.begin(2, &inputs).unwrap();
        let mut reader = request.as_slice();
        let mut scratch = [0; 16];
        assert_eq!(
            read_tensor_payload(&mut reader, 1, &mut scratch).unwrap(),
            inputs
        );
        assert_eq!(reader, b"C");
    }

    #[test]
    fn invalid_reply_lengths_and_sequences_retire_before_acknowledgment() {
        for (wire, refusal) in [
            (header(1, 99), Refusal::InvalidOutput),
            (header(2, 1), Refusal::Protocol),
            (header(1, 3), Refusal::ProviderLost),
        ] {
            let mut exchange = TensorExchange::prepare(4, 8).unwrap();
            exchange.begin(1, &[7]).unwrap();
            let mut request = Vec::new();
            let mut reply = wire.as_slice();
            let observed = loop {
                match exchange.poll(&mut request, &mut reply) {
                    Ok(false) => {}
                    other => break other,
                }
            };
            assert_eq!(observed, Err(refusal));
            assert!(exchange.staged().is_none());
            assert_eq!(
                exchange.acknowledge(1, &mut request),
                Err(Refusal::Protocol)
            );
            assert_eq!(exchange.begin(2, &[7]), Err(Refusal::Protocol));
            assert_eq!(request, [header(1, 1).as_slice(), &[7]].concat());
        }
        let mut zero = header(1, 0).as_slice().to_vec();
        zero.push(17);
        let mut reader = zero.as_slice();
        assert_eq!(
            read_tensor_payload(&mut reader, 1, &mut [0; 8]),
            Err(Refusal::Capacity)
        );
        assert_eq!(reader, &[17]);
    }
}
