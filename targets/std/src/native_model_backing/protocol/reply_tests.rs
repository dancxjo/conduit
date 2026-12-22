use super::*;
use std::os::unix::net::UnixStream;

#[test]
fn nonblocking_receiver_yields_between_chunks_and_preserves_next_frame() {
    let (mut worker, mut supervisor) = UnixStream::pair().unwrap();
    supervisor.set_nonblocking(true).unwrap();
    let payload: Vec<_> = (0..29_696).flat_map(|v| (v as f32).to_le_bytes()).collect();
    assert_eq!(prepare(0), Err(R::UnsupportedProfile));
    assert_eq!(prepare(usize::MAX), Err(R::Capacity));
    let mut frame = prepare(payload.len()).unwrap();
    let address = frame.as_ptr();
    let mut received = 0;
    let name = 45u32.to_le_bytes();
    assert!(!poll(&mut supervisor, name, &mut frame, &mut received).unwrap());
    assert_eq!(received, 0);
    // Drain the socket concurrently even on hosts with a small send buffer.
    std::thread::scope(|scope| {
        let sender = scope.spawn(|| {
            send(&mut worker, 45, &payload, false).unwrap();
            send(&mut worker, 46, &[7; 8], false).unwrap();
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut polls = 0;
        loop {
            let before = received;
            let complete = poll(&mut supervisor, name, &mut frame, &mut received).unwrap();
            polls += 1;
            assert!(received - before <= CHUNK);
            if complete {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            if before == received {
                std::thread::yield_now();
            }
        }
        assert!(polls >= frame.len().div_ceil(CHUNK));
        sender.join().unwrap();
    });
    assert_eq!(frame.as_ptr(), address);
    assert_eq!(&frame[HEADER..], payload);
    let mut next = [0; 12];
    supervisor.read_exact(&mut next).unwrap();
    assert_eq!(&next[..HEADER], &46u32.to_le_bytes());
    assert_eq!(&next[HEADER..], &[7; 8]);
}

#[test]
fn stale_header_and_truncated_payload_are_distinct_and_never_complete() {
    let mut frame = [0; 12];
    let name = 1u32.to_le_bytes();
    let mut received = 0;
    assert!(!poll(&mut &[2, 0][..], name, &mut frame, &mut received).unwrap());
    assert_eq!(
        poll(&mut &[0, 0][..], name, &mut frame, &mut received),
        Err(R::Protocol)
    );
    assert_eq!(received, HEADER);
    received = 0;
    let mut partial = &[1, 0, 0, 0, 4, 5][..];
    assert!(!poll(&mut partial, name, &mut frame, &mut received).unwrap());
    assert_eq!(
        poll(&mut partial, name, &mut frame, &mut received),
        Err(R::ProviderLost)
    );
    assert_eq!(received, 6);
}

#[test]
fn short_and_multi_chunk_writes_preserve_exact_frame_boundaries() {
    struct Sink(Vec<u8>, usize);
    impl Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            assert!(bytes.len() <= CHUNK);
            self.1 += 1;
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    for size in [4, 8, 16, 59, 60, 61, CHUNK, CHUNK + 1, 118_784] {
        let mut sink = Sink(Vec::new(), 0);
        let payload = vec![42; size];
        send(&mut sink, 7, &payload, true).unwrap();
        assert_eq!(
            sink.0,
            [
                7u32.to_le_bytes().as_slice(),
                &(size as u32).to_le_bytes(),
                &payload
            ]
            .concat()
        );
        if size <= 16 {
            assert_eq!(sink.1, 1);
        }
    }
}

#[test]
fn bounded_extent_never_controls_allocation_or_consumes_the_next_frame() {
    let mut frame = prepare(4 + 661_500 * 4).unwrap();
    let address = frame.as_ptr();
    let mut wire = Vec::new();
    for (id, bytes) in [(1, 29_696 * 4), (2, 20_992 * 4)] {
        send(&mut wire, id, &vec![id as u8; bytes], true).unwrap();
    }
    let mut input = wire.as_slice();
    for (id, bytes) in [(1u32, 29_696 * 4), (2, 20_992 * 4)] {
        let mut received = 0;
        let before = input.len();
        while !poll_bounded(&mut input, id.to_le_bytes(), &mut frame, &mut received, 4).unwrap() {
            assert!(received < bytes + BOUNDED_HEADER);
        }
        assert_eq!(before - input.len(), bytes + BOUNDED_HEADER);
        assert_eq!(received, bytes + BOUNDED_HEADER);
        assert!(frame[BOUNDED_HEADER..received]
            .iter()
            .all(|&b| b == id as u8));
        assert_eq!(frame.as_ptr(), address);
    }
    assert!(input.is_empty());
}

#[test]
fn malformed_bounded_extent_is_refused_before_payload_and_partial_frame_cannot_finish() {
    let mut frame = prepare(4 + 16).unwrap();
    let sequence = 5u32.to_le_bytes();
    for size in [0u32, 7, 20, u32::MAX] {
        let wire = [sequence.as_slice(), &size.to_le_bytes(), &[1; 16]].concat();
        let mut input = wire.as_slice();
        let mut received = 0;
        assert_eq!(
            poll_bounded(&mut input, sequence, &mut frame, &mut received, 4),
            Err(R::InvalidOutput)
        );
        assert_eq!(input.len(), 16);
    }
    let mut received = 0;
    let mut wire = Vec::new();
    send(&mut wire, 5, &[1; 8], true).unwrap();
    for byte in &wire[..wire.len() - 1] {
        assert!(!poll_bounded(
            &mut std::slice::from_ref(byte),
            sequence,
            &mut frame,
            &mut received,
            4
        )
        .unwrap());
    }
    assert_eq!(
        poll_bounded(&mut &[][..], sequence, &mut frame, &mut received, 4),
        Err(R::ProviderLost)
    );
}
