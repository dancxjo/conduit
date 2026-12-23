use super::*;
use std::io;
struct Sink {
    bytes: Vec<u8>,
    chunk: usize,
    blocked: bool,
}
impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.blocked {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let count = self.chunk.min(bytes.len());
        self.bytes.extend_from_slice(&bytes[..count]);
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        panic!("fixed unbuffered transport must not flush")
    }
}
struct Source {
    bytes: [u8; 8],
    offset: usize,
    chunk: usize,
    blocked: bool,
}
impl Read for Source {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.blocked {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let count = out.len().min(self.chunk).min(8 - self.offset);
        out[..count].copy_from_slice(&self.bytes[self.offset..self.offset + count]);
        self.offset += count;
        Ok(count)
    }
}
fn pipes(sequence: u32, value: f32) -> (Sink, Source) {
    let mut bytes = [0; 8];
    bytes[..4].copy_from_slice(&sequence.to_le_bytes());
    bytes[4..].copy_from_slice(&value.to_bits().to_le_bytes());
    (
        Sink {
            bytes: Vec::new(),
            chunk: 1,
            blocked: false,
        },
        Source {
            bytes,
            offset: 0,
            chunk: 1,
            blocked: false,
        },
    )
}
#[test]
fn partial_io_and_blocked_ack_never_publish_early_or_duplicate() {
    let mut exchange = Exchange::prepare(crate::native_model_backing::Layout::Scalar).unwrap();
    exchange.begin(7, &(-0.0f32).to_le_bytes()).unwrap();
    assert_eq!(
        exchange.begin(8, &(1.0f32).to_le_bytes()),
        Err(NativeBackingRefusal::Protocol)
    );
    let (mut sink, mut source) = pipes(7, -0.0);
    sink.blocked = true;
    assert!(!exchange.poll(&mut sink, &mut source).unwrap());
    assert!(sink.bytes.is_empty());
    sink.blocked = false;
    for _ in 0..15 {
        assert!(!exchange.poll(&mut sink, &mut source).unwrap());
    }
    assert!(exchange.poll(&mut sink, &mut source).unwrap());
    assert_eq!(sink.bytes.len(), 9);
    sink.blocked = true;
    assert_eq!(exchange.take(&mut sink).unwrap(), None);
    sink.blocked = false;
    assert_eq!(
        exchange.take(&mut sink).unwrap().unwrap()[..4],
        (-0.0f32).to_le_bytes()
    );
    assert_eq!(sink.bytes[9], b'C');
    assert_eq!(exchange.take(&mut sink).unwrap(), None);
    assert_eq!(sink.bytes.len(), 10);
}
#[test]
fn cancellation_after_ready_revokes_value_and_ack_and_cannot_restart() {
    let mut exchange = Exchange::prepare(crate::native_model_backing::Layout::Scalar).unwrap();
    exchange.begin(1, &(5.0f32).to_le_bytes()).unwrap();
    let (mut sink, mut source) = pipes(1, 5.0);
    sink.chunk = 9;
    source.chunk = 8;
    assert!(exchange.poll(&mut sink, &mut source).unwrap());
    exchange.revoke();
    exchange.revoke();
    assert_eq!(exchange.take(&mut sink).unwrap(), None);
    assert_eq!(
        exchange.poll(&mut sink, &mut source),
        Err(NativeBackingRefusal::Protocol)
    );
    assert_eq!(
        exchange.begin(2, &(5.0f32).to_le_bytes()),
        Err(NativeBackingRefusal::Protocol)
    );
    assert_eq!(sink.bytes.len(), 9);
}
#[test]
fn wrong_sequence_invalid_value_and_eof_cannot_be_acknowledged() {
    for (sequence, value, expected) in [
        (2, 5.0, NativeBackingRefusal::Protocol),
        (1, 6.0, NativeBackingRefusal::InvalidOutput),
    ] {
        let mut exchange = Exchange::prepare(crate::native_model_backing::Layout::Scalar).unwrap();
        exchange.begin(1, &(5.0f32).to_le_bytes()).unwrap();
        let (mut sink, mut source) = pipes(sequence, value);
        sink.chunk = 9;
        source.chunk = 8;
        assert_eq!(exchange.poll(&mut sink, &mut source), Err(expected));
        assert_eq!(exchange.take(&mut sink).unwrap(), None);
        assert_eq!(sink.bytes.len(), 9);
    }
    let mut exchange = Exchange::prepare(crate::native_model_backing::Layout::Scalar).unwrap();
    exchange.begin(1, &(5.0f32).to_le_bytes()).unwrap();
    let (mut sink, mut source) = pipes(1, 5.0);
    sink.chunk = 9;
    source.offset = 8;
    assert_eq!(
        exchange.poll(&mut sink, &mut source),
        Err(NativeBackingRefusal::ProviderLost)
    );
    assert_eq!(exchange.take(&mut sink).unwrap(), None);
}

#[test]
fn actual_nonblocking_unix_pipes_keep_partial_reply_private_until_ack() {
    use std::os::unix::net::UnixStream;
    let (mut input, mut worker_input) = UnixStream::pair().unwrap();
    let (mut worker_output, mut output) = UnixStream::pair().unwrap();
    super::super::nonblocking(&input).unwrap();
    super::super::nonblocking(&output).unwrap();
    let mut exchange = Exchange::prepare(crate::native_model_backing::Layout::Scalar).unwrap();
    exchange.begin(17, &(2.5f32).to_le_bytes()).unwrap();
    assert!(!exchange.poll(&mut input, &mut output).unwrap());
    let mut request = [0; 9];
    worker_input.read_exact(&mut request).unwrap();
    assert_eq!(request[0], 1);
    assert_eq!(&request[1..5], &17u32.to_le_bytes());
    worker_output.write_all(&request[1..4]).unwrap();
    assert!(!exchange.poll(&mut input, &mut output).unwrap());
    assert_eq!(exchange.take(&mut input).unwrap(), None);
    worker_output.write_all(&request[4..]).unwrap();
    assert!(exchange.poll(&mut input, &mut output).unwrap());
    assert_eq!(
        exchange.take(&mut input).unwrap().unwrap()[..4],
        2.5f32.to_le_bytes()
    );
    let mut ack = [0];
    worker_input.read_exact(&mut ack).unwrap();
    assert_eq!(ack, *b"C");
}

#[test]
fn pair_waits_for_both_outputs_and_rejects_a_corrupt_second_value_before_ack() {
    use crate::native_model_backing::Layout;
    for valid in [true, false] {
        let mut exchange = Exchange::prepare(Layout::Pair).unwrap();
        let (mut sink, _) = pipes(1, 0.);
        sink.chunk = 13;
        assert_eq!(
            exchange.begin(1, &(1f32).to_le_bytes()),
            Err(NativeBackingRefusal::InvalidInput)
        );
        exchange
            .begin_parts(1, &[&1.25f32.to_le_bytes(), &(-2.5f32).to_le_bytes()])
            .unwrap();
        let first = [1u32.to_le_bytes(), (-2.5f32).to_le_bytes()].concat();
        let mut fragment = first.as_slice();
        assert!(!exchange.poll(&mut sink, &mut fragment).unwrap());
        assert_eq!(exchange.take(&mut sink).unwrap(), None);
        assert_eq!(sink.bytes.len(), 13);
        let second = if valid { 1.25f32 } else { -2.5f32 }.to_le_bytes();
        let ready = exchange.poll(&mut sink, &mut second.as_slice());
        if valid {
            assert_eq!(ready, Ok(true));
            assert_eq!(
                exchange.take(&mut sink).unwrap().unwrap()[..8],
                [(-2.5f32).to_le_bytes(), 1.25f32.to_le_bytes()].concat()
            );
            assert_eq!(&sink.bytes[13..], b"C");
        } else {
            assert_eq!(ready, Err(NativeBackingRefusal::InvalidOutput));
            assert_eq!(exchange.take(&mut sink).unwrap(), None);
            assert_eq!(sink.bytes.len(), 13);
        }
    }
}

#[test]
fn mixed_reply_requires_every_integer_and_float_byte_before_ack() {
    let payload = [
        (i64::MIN + 37).to_le_bytes().as_slice(),
        &(-0.0f32).to_le_bytes(),
    ]
    .concat();
    for corrupt in [None, Some(7), Some(11)] {
        let mut exchange = Exchange::prepare(Layout::Mixed).unwrap();
        let (mut sink, _) = pipes(1, 0.);
        sink.chunk = 17;
        assert_eq!(
            exchange.begin(1, &payload[..8]),
            Err(NativeBackingRefusal::InvalidInput)
        );
        exchange
            .begin_parts(1, &[&payload[..8], &payload[8..]])
            .unwrap();
        let mut reply = [1u32.to_le_bytes().as_slice(), &payload].concat();
        if let Some(index) = corrupt {
            reply[4 + index] ^= 0x80;
        }
        assert!(!exchange.poll(&mut sink, &mut &reply[..15]).unwrap());
        assert_eq!(exchange.take(&mut sink).unwrap(), None);
        assert_eq!(&sink.bytes[5..], payload.as_slice());
        let result = exchange.poll(&mut sink, &mut &reply[15..]);
        if corrupt.is_some() {
            assert_eq!(result, Err(NativeBackingRefusal::InvalidOutput));
            assert_eq!(exchange.take(&mut sink).unwrap(), None);
            assert_eq!(sink.bytes.len(), 17);
        } else {
            assert_eq!(result, Ok(true));
            assert_eq!(
                &exchange.take(&mut sink).unwrap().unwrap()[..12],
                payload.as_slice()
            );
            assert_eq!(&sink.bytes[17..], b"C");
        }
    }
}

#[test]
fn sequence_keeps_canonical_request_padding_but_only_returns_active_bytes() {
    let layout = Layout::Sequence;
    let payload = i64::MIN.to_le_bytes();
    assert_eq!(
        layout.pack(&payload, &mut [0; 16]),
        Err(NativeBackingRefusal::Protocol)
    );
    for size in [0, 7, 9, 24] {
        assert_eq!(
            layout.pack(&[0; 24][..size], &mut [0; 17]),
            Err(NativeBackingRefusal::InvalidInput)
        );
    }
    for (index, value) in [(8, 1), (16, 0), (16, 2), (16, 3)] {
        let mut request = [0; 17];
        layout.pack(&payload, &mut request).unwrap();
        request[index] = value;
        assert_ne!(layout.unpack(&request), Ok(payload.as_slice()));
    }

    let mut exchange = Exchange::prepare(layout).unwrap();
    let address = exchange.reply[reply::BOUNDED_HEADER..].as_ptr();
    let wide = [payload, i64::MAX.to_le_bytes()].concat();
    for (id, expected) in [(1, wide.as_slice()), (2, payload.as_slice())] {
        let (mut sink, _) = pipes(id, 0.);
        sink.chunk = 22;
        exchange.begin(id, expected).unwrap();
        let mut frame = Vec::new();
        reply::send(&mut frame, id, expected, true).unwrap();
        assert_eq!(frame.len(), reply::BOUNDED_HEADER + expected.len());
        let mut input = frame.as_slice();
        assert!(!exchange.poll(&mut sink, &mut input).unwrap());
        assert_eq!(exchange.take(&mut sink).unwrap(), None);
        assert_eq!(input.len(), expected.len());
        assert!(exchange.poll(&mut sink, &mut input).unwrap());
        sink.blocked = true;
        assert_eq!(exchange.take(&mut sink).unwrap(), None);
        sink.blocked = false;
        let received = exchange.take(&mut sink).unwrap().unwrap();
        assert_eq!(received, expected);
        assert_eq!(received.as_ptr(), address);
        assert_eq!(exchange.take(&mut sink).unwrap(), None);
        assert_eq!(&sink.bytes[22..], b"C");
    }
    for wrong in [wide.as_slice(), &0i64.to_le_bytes()] {
        let mut exchange = Exchange::prepare(layout).unwrap();
        let mut sink = Vec::new();
        exchange.begin(1, &payload).unwrap();
        let mut frame = Vec::new();
        reply::send(&mut frame, 1, wrong, true).unwrap();
        let mut input = frame.as_slice();
        assert!(!exchange.poll(&mut sink, &mut input).unwrap());
        assert_eq!(
            exchange.poll(&mut sink, &mut input),
            Err(NativeBackingRefusal::InvalidOutput)
        );
        assert_eq!(exchange.take(&mut sink).unwrap(), None);
        assert_eq!(sink.len(), 22);
    }
}

#[test]
fn expand_checks_split_scalars_before_the_rest_of_the_frame_arrives() {
    let scalar = 1.2345f32.to_le_bytes();
    for corrupt in [0, 3, 4, 4091, 4092, 118_783] {
        let mut exchange = Exchange::prepare(Layout::Expand).unwrap();
        exchange.begin(11, &scalar).unwrap();
        let mut request = Vec::new();
        let header = 11u32.to_le_bytes();
        let mut prefix = &header[..3];
        assert!(!exchange.poll(&mut request, &mut prefix).unwrap());
        let mut payload = vec![header[3]];
        payload.extend(scalar.into_iter().cycle().take(corrupt + 1));
        payload[corrupt + 1] ^= 1;
        let mut source = payload.as_slice();
        loop {
            match exchange.poll(&mut request, &mut source) {
                Ok(false) => assert!(!source.is_empty(), "missed corrupt byte {corrupt}"),
                Err(NativeBackingRefusal::InvalidOutput) => break,
                other => panic!("unexpected reply at byte {corrupt}: {other:?}"),
            }
        }
        assert!(source.is_empty());
        assert!(exchange.take(&mut request).unwrap().is_none());
        assert_eq!(request.len(), 9);
        assert_eq!(
            exchange.poll(&mut request, &mut source),
            Err(NativeBackingRefusal::Protocol)
        );
    }
}

#[test]
fn borrowed_mixed_ports_share_one_prepared_envelope_and_revoke_clears_both_frames() {
    let layout = Layout::Mixed;
    let mut exchange = Exchange::prepare(layout).unwrap();
    let capacity = exchange.frame_capacity();
    assert!(capacity >= (5 + layout.wire_bytes() + 4 + layout.reply_bytes()) as u64);
    let integer = i64::MIN.to_le_bytes();
    let scalar = (-0.0f32).to_le_bytes();
    assert_eq!(
        exchange.begin_parts(4, &[&integer]),
        Err(NativeBackingRefusal::InvalidInput)
    );
    let payload = [0xa5; 12];
    for wrong in [
        &[&payload[..]][..],
        &[&payload[..4], &payload[4..]],
        &[&payload[..7], &payload[7..]],
        &[&payload[..8], &payload[8..], &[]],
    ] {
        assert_eq!(
            exchange.begin_parts(4, wrong),
            Err(NativeBackingRefusal::InvalidInput)
        );
        assert!(exchange.request.iter().all(|&v| v == 0));
    }
    exchange.begin_parts(4, &[&integer, &scalar]).unwrap();
    assert_eq!(&exchange.request[5..13], &integer);
    assert_eq!(&exchange.request[13..], &scalar);
    exchange.reply.fill(7);
    exchange.revoke();
    assert!(exchange
        .request
        .iter()
        .chain(&exchange.reply)
        .all(|&x| x == 0));
    assert_eq!(exchange.frame_capacity(), capacity);
    assert_eq!(
        exchange.begin_parts(5, &[&integer, &scalar]),
        Err(NativeBackingRefusal::Protocol)
    );
}

#[test]
fn every_output_must_match_before_acknowledging_a_single_input() {
    for second in [-0.0f32, 0.0f32] {
        let mut exchange = Exchange::prepare(Layout::Duplicate).unwrap();
        let value = (-0.0f32).to_le_bytes();
        exchange.begin(7, &value).unwrap();
        let mut sink = Vec::new();
        let bytes = [7u32.to_le_bytes(), value, second.to_le_bytes()].concat();
        let mut source = bytes.as_slice();
        let result = exchange.poll(&mut sink, &mut source);
        if second.is_sign_negative() {
            assert_eq!(result, Ok(true));
            assert_eq!(exchange.take(&mut sink).unwrap(), Some(&bytes[4..]));
            assert_eq!(sink.last(), Some(&b'C'));
        } else {
            assert_eq!(result, Err(NativeBackingRefusal::InvalidOutput));
            assert_eq!(exchange.take(&mut sink).unwrap(), None);
            assert_eq!(sink.len(), 9);
        }
    }
}
