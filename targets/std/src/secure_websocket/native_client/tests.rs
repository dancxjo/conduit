//! Deterministic TCP fences plus one actual TLS/WebSocket native-policy exchange.
use super::*;
use rcgen::{generate_simple_self_signed, CertifiedKey};
use rustls::pki_types::PrivatePkcs8KeyDer;
use std::net::Ipv4Addr;
fn budget() -> NativeClientIoBudget {
    NativeClientIoBudget {
        deadline: Instant::now() + Duration::from_secs(2),
        read_calls: 64,
        read_bytes: 256 * 1024,
        write_calls: 64,
        write_bytes: 256 * 1024,
    }
}
fn pair() -> (ClientTcpStream, TcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (stream, _) = listener.accept().unwrap();
    (
        ClientTcpStream::new(stream, Duration::from_secs(2), Some(budget())),
        peer,
    )
}
#[test]
fn native_read_bytes_are_fenced_before_socket_data_reaches_parser() {
    let (mut guarded, mut peer) = pair();
    guarded.fence.as_mut().unwrap().budget.read_bytes = 3;
    peer.write_all(b"abcde").unwrap();
    let mut output = [0; 16];
    assert_eq!(guarded.read(&mut output).unwrap(), 3);
    assert_eq!(&output[..3], b"abc");
    assert!(guarded.read(&mut output).is_err());
    assert_eq!(
        guarded.fence.as_ref().unwrap().failed,
        Some(NativeClientIoRefusal::ReadBytes)
    );
    assert_eq!(guarded.fence.as_ref().unwrap().budget.read_bytes, 0);
}
#[test]
fn peer_progress_never_resets_read_calls_or_absolute_deadline() {
    let (mut guarded, mut peer) = pair();
    let deadline = guarded.fence.as_ref().unwrap().budget.deadline;
    guarded.fence.as_mut().unwrap().budget.read_calls = 1;
    peer.write_all(b"ab").unwrap();
    let mut one = [0];
    assert_eq!(guarded.read(&mut one).unwrap(), one.len());
    assert_eq!(guarded.fence.as_ref().unwrap().budget.deadline, deadline);
    assert_eq!(guarded.fence.as_ref().unwrap().budget.read_calls, 0);
    assert!(guarded.read(&mut one).is_err());
    assert_eq!(
        guarded.fence.as_ref().unwrap().failed,
        Some(NativeClientIoRefusal::ReadCalls)
    );
}
#[test]
fn native_write_budget_and_deadline_are_terminal_but_ordinary_stream_is_unfenced() {
    let (mut guarded, _peer) = pair();
    guarded.fence.as_mut().unwrap().budget.write_bytes = 2;
    assert_eq!(guarded.write(b"abcd").unwrap(), 2);
    assert!(guarded.write(b"c").is_err());
    assert_eq!(
        guarded.fence.as_ref().unwrap().failed,
        Some(NativeClientIoRefusal::WriteBytes)
    );
    let (mut guarded, _peer) = pair();
    guarded.fence.as_mut().unwrap().budget.deadline = Instant::now();
    assert_eq!(
        guarded.read(&mut [0]).unwrap_err().kind(),
        ErrorKind::TimedOut
    );
    assert_eq!(
        guarded.fence.as_ref().unwrap().failed,
        Some(NativeClientIoRefusal::Deadline)
    );
    let (mut ordinary, mut peer) = pair();
    ordinary.fence = None;
    peer.write_all(b"plain").unwrap();
    let mut bytes = [0; 5];
    ordinary.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"plain");
    assert!(ordinary.fence.is_none());
}
#[test]
fn absolute_native_deadline_limits_incomplete_stream_without_peer_reset() {
    let (mut guarded, mut peer) = pair();
    guarded.fence.as_mut().unwrap().budget.deadline = Instant::now() + Duration::from_millis(80);
    peer.write_all(b"x").unwrap();
    let started = Instant::now();
    assert!(guarded.read_exact(&mut [0; 2]).is_err());
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(
        guarded.fence.as_ref().unwrap().budget.read_bytes,
        256 * 1024 - 1
    );
}
#[test]
fn ordinary_control_io_deadline_cannot_be_extended() {
    let (mut stream, mut peer) = pair();
    stream.fence = None;
    peer.write_all(b"x").unwrap();
    let expired = Instant::now();
    stream.tighten_io_deadline(expired + Duration::from_secs(1));
    stream.tighten_io_deadline(expired);
    stream.tighten_io_deadline(expired + Duration::from_secs(2));
    assert_eq!(stream.io_deadline, Some(expired));
    assert_eq!(
        stream.read(&mut [0]).unwrap_err().kind(),
        ErrorKind::TimedOut
    );
    assert_eq!(stream.write(b"y").unwrap_err().kind(), ErrorKind::TimedOut);
    assert_eq!(stream.flush().unwrap_err().kind(), ErrorKind::TimedOut);
}

#[test]
fn native_partial_receipt_never_claims_closed_third_party_allocation() {
    let receipt = native_client_limits();
    assert_eq!(receipt.websocket_message_bytes, 65536);
    assert_eq!(receipt.websocket_frame_bytes, 65536);
    assert_eq!(receipt.websocket_read_chunk_bytes, 65536);
    assert_eq!(receipt.websocket_write_bytes, 65568);
    assert!(receipt.session_resumption_disabled);
    assert_eq!(receipt.whole_managed_backing_bytes, None);
    let mut invalid = budget();
    invalid.read_calls = 0;
    assert!(invalid.validate().is_err());
}
#[test]
fn native_tls_client_uses_fixed_limits_and_preserves_pinned_identity() {
    let CertifiedKey { cert, signing_key } =
        generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let certificate = cert.der().clone();
    let binding: [u8; 32] = Sha256::digest(certificate.as_ref()).into();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(signing_key.serialize_der()));
    let config =
        ServerConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key)
            .unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let connection = ServerConnection::new(Arc::new(config)).unwrap();
        let mut socket = tungstenite::accept(StreamOwned::new(connection, stream)).unwrap();
        assert_eq!(
            socket.read().unwrap(),
            Message::binary(&b"native-policy"[..])
        );
        socket
            .send(Message::binary(&b"bounded-response"[..]))
            .unwrap();
    });
    let mut client = SecureWebSocketClientLine::connect_native_pinned(
        address,
        &format!("wss://localhost:{}/conduit", address.port()),
        "localhost",
        binding,
        Duration::from_secs(2),
        budget(),
    )
    .unwrap();
    assert_eq!(client.native_limits_receipt(), Some(native_client_limits()));
    client.send_binary(b"native-policy").unwrap();
    let mut output = [0; 64];
    let length = client.receive_binary(&mut output).unwrap();
    assert_eq!(&output[..length], b"bounded-response");
    assert!(client.send_binary(&vec![0; MESSAGE_BYTES + 1]).is_err());
    client.socket.get_mut().sock.fence.as_mut().unwrap().failed =
        Some(NativeClientIoRefusal::ReadCalls);
    assert!(unsafe { client.renew_native_operation_for_preparation(budget()) }.is_err());
    server.join().unwrap();
}
