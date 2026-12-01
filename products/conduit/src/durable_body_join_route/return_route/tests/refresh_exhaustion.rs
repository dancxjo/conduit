use super::*;
use conduit_std_host::secure_websocket::SecureWebSocketClientLine;
use rcgen::{generate_simple_self_signed, CertifiedKey};

#[test]
fn exhausted_hosted_refresh_reports_refusal_only_to_the_current_bearer() {
    let (_, state) = crate::durable_host::tests::fixture();
    std::fs::create_dir(&state).unwrap();
    let CertifiedKey { cert, signing_key } =
        generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let certificate = state.join("tls-cert.pem");
    let private_key = state.join("tls-key.pem");
    std::fs::write(&certificate, cert.pem()).unwrap();
    std::fs::write(&private_key, signing_key.serialize_pem()).unwrap();

    let reserved = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let bind = reserved.local_addr().unwrap();
    drop(reserved);
    let listener =
        SecureWebSocketListener::bind(bind, &certificate, &private_key, 8192, true).unwrap();
    let endpoint = std::net::SocketAddr::from(([127, 0, 0, 1], bind.port()));
    let grant = Grant::issue(&receipt(), MaskSelection::Terminal).unwrap();
    let timeout = Duration::from_secs(5);

    for authenticated in [true, false] {
        let mut token = grant.token;
        if !authenticated {
            token[0] ^= 1;
        }
        std::thread::scope(|scope| {
            let client = scope.spawn(|| {
                let mut line = SecureWebSocketClientLine::connect_pinned(
                    endpoint,
                    &format!("wss://{endpoint}/member"),
                    "127.0.0.1",
                    listener.certificate_binding_sha256(),
                    timeout,
                    8192,
                )
                .unwrap();
                let request = serde_json::json!({
                    "schema": refresh::REFRESH_SCHEMA,
                    "sequence": 0,
                    "request": request(),
                    "token": token,
                    "mask": "terminal",
                });
                for frame in chunks_at(&serde_json::to_vec(&request).unwrap(), 4096) {
                    line.send_binary(&frame).unwrap();
                }
                let mut bytes = [0; 8192];
                let received = line.receive_binary(&mut bytes);
                if authenticated {
                    let response: serde_json::Value =
                        serde_json::from_slice(&bytes[..received.unwrap()]).unwrap();
                    assert_eq!(
                        response["schema"],
                        "conduit.body/native-owner-return-refresh-response@1"
                    );
                    assert_eq!(response["face"]["code"], "face-refresh-capacity-exhausted");
                    assert_eq!(response["grant"], serde_json::Value::Null);
                } else {
                    assert!(received.is_err());
                }
            });
            let result = show_ack::acknowledge_show(
                &listener,
                &state,
                &grant,
                1,
                Instant::now() + timeout,
                false,
            );
            client.join().unwrap();
            if authenticated {
                assert!(matches!(result, Ok(show_ack::ShowGate::Stopped)));
            } else {
                assert_eq!(
                    result.err().unwrap(),
                    "native Face refresh grant or basis invalid"
                );
            }
        });
    }
    std::fs::remove_dir_all(state.parent().unwrap()).unwrap();
}
