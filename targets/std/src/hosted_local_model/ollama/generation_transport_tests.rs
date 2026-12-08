#[cfg(unix)]
mod unix {
    use super::super::{test_support::*, *};
    use std::{thread, time::Instant};

    #[test]
    fn cancelled_before_dispatch_never_contacts_provider() {
        let server = Server::start([]);
        let mut transport = Transport::prepare(&server.endpoint).unwrap();
        transport.cancellation.cancel();
        assert_eq!(
            transport.generate(b"{}"),
            Err(LocalModelAdapterTerminal::Cancelled)
        );
        assert!(server.requests.try_recv().is_err());
    }

    #[test]
    fn stalled_response_cancellation_reaps_before_return_and_discards_bytes() {
        let server = Server::start([Response::Hold(LATE)]);
        let mut transport = Transport::prepare(&server.endpoint).unwrap();
        let cancellation = transport.cancellation();
        let worker = thread::spawn(move || transport.generate(b"{}").map(<[u8]>::to_vec));
        server.request();
        let started = Instant::now();
        cancellation.cancel();
        assert_eq!(
            worker.join().unwrap(),
            Err(LocalModelAdapterTerminal::Cancelled)
        );
        server.closed.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(started.elapsed() < Duration::from_secs(2));
        println!(
            "cancel-to-local-release-ms={}",
            started.elapsed().as_millis()
        );
    }

    #[test]
    fn timeout_loss_and_success_have_distinct_transport_dispositions() {
        let server = Server::start([Response::Hold(LATE), Response::Lost, Response::Json(FRESH)]);
        let mut transport = Transport::prepare(&server.endpoint).unwrap();
        transport.process.set_timeout(Duration::from_millis(40));
        assert_eq!(
            transport.generate(b"{}"),
            Err(LocalModelAdapterTerminal::TimedOut)
        );
        transport.process.set_timeout(Duration::from_secs(2));
        assert_eq!(
            transport.generate(b"{}"),
            Err(LocalModelAdapterTerminal::ProviderLost)
        );
        assert_eq!(transport.generate(b"{}"), Ok(FRESH.as_bytes()));
    }

    #[test]
    fn old_cancellation_token_cannot_abort_a_fresh_transport() {
        let server = Server::start([Response::Hold(FRESH)]);
        let old = Transport::prepare(&server.endpoint).unwrap();
        let old_token = old.cancellation();
        drop(old);
        let mut replacement = Transport::prepare(&server.endpoint).unwrap();
        let running = thread::spawn(move || replacement.generate(b"{}").map(<[u8]>::to_vec));
        server.request();
        old_token.cancel();
        server.send_late();
        assert_eq!(running.join().unwrap(), Ok(FRESH.as_bytes().to_vec()));
    }

    #[test]
    fn oversized_response_is_not_parsed_as_a_retained_success_prefix() {
        let server = Server::start([Response::Bytes(vec![b'x'; MAXIMUM_RESPONSE_BYTES + 1])]);
        let mut transport = Transport::prepare(&server.endpoint).unwrap();
        let result = transport.generate(b"{}");
        assert!(
            matches!(
                result,
                Err(LocalModelAdapterTerminal::ResponseBoundExceeded)
            ),
            "expected wire capacity refusal, observed terminal {:?}",
            result.as_ref().err()
        );
    }

    #[test]
    fn model_wire_metadata_above_the_ordinary_process_cap_is_preserved() {
        let response = serde_json::to_vec(&serde_json::json!({
            "response": "text", "done": true, "context": vec![0; 70_000],
            "prompt_eval_count": 1, "eval_count": 1,
        }))
        .unwrap();
        assert!(response.len() > 131_116);
        let server = Server::start([Response::Bytes(response.clone())]);
        let mut transport = Transport::prepare(&server.endpoint).unwrap();
        assert_eq!(MAXIMUM_RESPONSE_BYTES, 16 * 1024 * 1024);
        let retained = transport.generate(b"{}").unwrap();
        assert!(
            retained == response,
            "valid model wire metadata was changed or truncated"
        );
    }

    #[test]
    fn success_and_loss_reuse_the_same_prepared_wire_storage() {
        let server = Server::start([Response::Json(FRESH), Response::Lost, Response::Json(FRESH)]);
        let mut transport = Transport::prepare(&server.endpoint).unwrap();
        let address = transport.process.stdout().retained.as_ptr();
        let capacity = transport.process.stdout().retained.capacity();
        assert_eq!(capacity, MAXIMUM_RESPONSE_BYTES);
        assert_eq!(transport.generate(b"{}"), Ok(FRESH.as_bytes()));
        assert_eq!(
            transport.generate(b"{}"),
            Err(LocalModelAdapterTerminal::ProviderLost)
        );
        assert_eq!(transport.generate(b"{}"), Ok(FRESH.as_bytes()));
        assert_eq!(transport.process.stdout().retained.as_ptr(), address);
        assert_eq!(transport.process.stdout().retained.capacity(), capacity);
    }

    #[test]
    fn prepared_json_refuses_overflow_before_dispatch_and_reuses_storage() {
        let server = Server::start([Response::Json(FRESH), Response::Json(FRESH)]);
        let mut transport = Transport::prepare(&server.endpoint).unwrap();
        assert_eq!(transport.request.capacity(), MAXIMUM_REQUEST_BYTES);
        // Exercise the same prepared writer with a deliberately small test slot.
        transport.request = Vec::with_capacity(14);
        let address = transport.request.as_ptr();
        let large = serde_json::json!({"prompt": "too large"});
        assert_eq!(
            transport.generate_json(&large),
            Err(LocalModelAdapterTerminal::Refused)
        );
        assert!(server.requests.try_recv().is_err());
        assert_eq!(transport.request.as_ptr(), address);
        let exact = serde_json::json!({"prompt": "a"});
        let probe = crate::allocation_probe::begin();
        super::super::super::wire_buffer::serialize_into(&mut transport.request, 14, &exact)
            .unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        assert_eq!(transport.request.len(), 14);
        assert_eq!(transport.generate_json(&exact), Ok(FRESH.as_bytes()));
        assert_eq!(transport.generate_json(&exact), Ok(FRESH.as_bytes()));
        assert_eq!(transport.request.as_ptr(), address);
    }

    #[cfg(all(target_os = "linux", conduit_prepared_process_layout))]
    #[test]
    fn selected_curl_buffer_and_command_preparation_fit_the_worker_charge() {
        let endpoint = "http://127.0.0.1:11434";
        let program = std::path::Path::new("/usr/bin/curl");
        let probe = crate::allocation_probe::begin();
        let admitted = prepared_transport_backing_bytes(endpoint, program).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        let probe = crate::allocation_probe::begin();
        let transport = Transport::prepare_program(endpoint, program).unwrap();
        let requested = probe.finish_bytes();
        assert!(
            requested + transport.process.spawn_backing_bytes()
                <= admitted + Cancellation::backing_bytes()
        );
    }

    #[cfg(conduit_prepared_process_layout)]
    #[test]
    fn prepared_curl_spawn_requests_fit_the_reviewed_process_recipe() {
        let server = Server::start([Response::Json(FRESH), Response::Lost, Response::Json(FRESH)]);
        let mut transport = Transport::prepare(&server.endpoint).unwrap();
        assert!(
            transport.process.reserved_backing_bytes()
                >= MAXIMUM_RESPONSE_BYTES + MAXIMUM_DIAGNOSTIC_BYTES
        );
        let admitted = transport.process.spawn_backing_bytes();
        assert!(admitted > 0);
        for expected in [
            Ok(FRESH.as_bytes()),
            Err(LocalModelAdapterTerminal::ProviderLost),
            Ok(FRESH.as_bytes()),
        ] {
            let probe = crate::allocation_probe::begin();
            let result = transport.generate(b"{}");
            let requested = probe.finish_bytes();
            assert_eq!(result, expected);
            assert!(
                requested <= admitted,
                "curl requested {requested} against {admitted}"
            );
            println!("prepared curl spawn requested={requested} admitted={admitted}");
        }
    }

    #[test]
    fn buffered_cleanup_overflow_cannot_rewrite_an_established_terminal() {
        use std::os::unix::process::ExitStatusExt;
        for (terminal, expected, bound_retired) in [
            (
                ProcessTerminal::TimedOut,
                LocalModelAdapterTerminal::TimedOut,
                false,
            ),
            (
                ProcessTerminal::Cancelled,
                LocalModelAdapterTerminal::Cancelled,
                false,
            ),
            (
                ProcessTerminal::Exited(std::process::ExitStatus::from_raw(28 << 8)),
                LocalModelAdapterTerminal::TimedOut,
                false,
            ),
            (
                ProcessTerminal::ProviderLost("earlier pipe loss".into()),
                LocalModelAdapterTerminal::ProviderLost,
                false,
            ),
            (
                ProcessTerminal::ProviderLost("explicit bound retirement".into()),
                LocalModelAdapterTerminal::ResponseBoundExceeded,
                true,
            ),
            (
                ProcessTerminal::Exited(std::process::ExitStatus::from_raw(0)),
                LocalModelAdapterTerminal::ResponseBoundExceeded,
                false,
            ),
        ] {
            assert_eq!(
                finish(&terminal, bound_retired, MAXIMUM_RESPONSE_BYTES as u64 + 1),
                Err(expected)
            );
        }
    }
}
