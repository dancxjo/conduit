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
            send(&mut worker, 45, &payload, &[]).unwrap();
            send(&mut worker, 46, &[7; 8], &[0, 1]).unwrap();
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
    let mut next = [0; 14];
    supervisor.read_exact(&mut next).unwrap();
    assert_eq!(&next[..HEADER], &46u32.to_le_bytes());
    assert_eq!(&next[HEADER..], &[7, 7, 7, 7, 7, 7, 7, 7, 0, 1]);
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
        send(&mut sink, 7, &payload, &[0, 2]).unwrap();
        assert_eq!(
            sink.0,
            [7u32.to_le_bytes().as_slice(), &payload, &[0, 2]].concat()
        );
        if size <= 16 {
            assert_eq!(sink.1, 1);
        }
    }
}
