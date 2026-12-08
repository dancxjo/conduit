#[cfg(unix)]
mod unix {
    use super::super::*;
    use conduit_ai::ModelDerivedResult;
    use crate::hosted_local_model::ollama::{
        generation_transport::test_support::*,
        work_budget::tests::{finite_adapter_fixture, placement, set},
    };
    use std::time::{Duration, Instant};

    fn fixture(endpoint: String) -> (OllamaLocalModelAdapter, PlannedGear) {
        let mut adapter = finite_adapter_fixture();
        adapter.endpoint = endpoint;
        adapter
            .offer
            .supported_profiles
            .push(LocalModelKindProfile::GenerateFlow);
        let mut flow = placement();
        flow.kind_id = conduit_ai::LLM_GENERATE_FLOW_KIND.into();
        set(&mut flow, "maximum-input-bytes", 8);
        set(&mut flow, "maximum-output-bytes", 1024);
        adapter
            .prepare_background_generation(core::slice::from_ref(&flow))
            .unwrap();
        (adapter, flow)
    }

    fn complete(adapter: &mut OllamaLocalModelAdapter) -> (LocalModelAdapterTerminal, Vec<u8>) {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut output = Vec::new();
        loop {
            if let Some(terminal) = adapter.poll_generation(&mut output) {
                return (terminal, output);
            }
            assert!(
                Instant::now() < deadline,
                "generation cleanup exceeded two seconds"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn exchange_and_cancellation_fit_their_charge_and_reuse_the_slot() {
        use super::super::{Exchange, Slot, WorkerExit};
        use generation_transport::Cancellation;
        use std::sync::Arc;

        let probe = crate::allocation_probe::begin();
        let exchange = Arc::new(Exchange::default());
        let cancellation = Cancellation::new();
        assert_eq!(
            probe.finish_bytes(),
            Exchange::backing_bytes() + Cancellation::backing_bytes(),
        );

        let mut slot = Slot {
            input: Vec::with_capacity(8),
            output: Vec::with_capacity(16),
            placement: 0,
            next_sequence: 0,
            terminal: LocalModelAdapterTerminal::Failed,
        };
        let probe = crate::allocation_probe::begin();
        for sequence in 0..16 {
            slot.next_sequence = sequence;
            assert!(exchange.submit(slot).is_ok());
            let request = exchange.receive().unwrap();
            exchange.publish(request);
            slot = exchange.poll().unwrap().unwrap();
            assert_eq!(slot.next_sequence, sequence);
            cancellation.cancel();
            cancellation.reset();
        }
        exchange.close();
        assert!(exchange.receive().is_none());
        drop(WorkerExit(Arc::clone(&exchange)));
        assert!(exchange.poll().is_err());
        assert!(exchange.submit(slot).is_err());
        assert_eq!(probe.finish_bytes(), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn worker_adapter_clone_matches_its_memory_recipe() {
        use super::super::{adapter_clone_backing, clone_worker_adapter};
        let owner = finite_adapter_fixture();
        let probe = crate::allocation_probe::begin();
        let backing = adapter_clone_backing(&owner).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        let probe = crate::allocation_probe::begin();
        let copy = Box::new(clone_worker_adapter(&owner, None));
        assert_eq!(probe.finish_bytes(), backing);
        assert_eq!(copy.offer, owner.offer);
        assert_eq!(copy.endpoint, owner.endpoint);
    }

    #[test]
    fn worker_uses_only_the_initialized_curl_path() {
        let mut adapter = finite_adapter_fixture();
        let mut flow = placement();
        flow.kind_id = conduit_ai::LLM_GENERATE_FLOW_KIND.into();
        set(&mut flow, "maximum-input-bytes", 8);
        set(&mut flow, "maximum-output-bytes", 1024);
        let placements = std::sync::Arc::new(vec![flow.clone()]);

        adapter.generation_program = None;
        assert!(adapter.prepare_shared_background_generation(&placements).is_err());
        adapter.generation_program = Some("curl".into());
        assert!(adapter.prepare_shared_background_generation(&placements).is_err());

        let missing = std::env::temp_dir().join(format!(
            "conduit-missing-generation-curl-{}", std::process::id(),
        ));
        assert!(!missing.exists());
        adapter.generation_program = Some(missing);
        adapter.prepare_shared_background_generation(&placements).unwrap();
        assert_eq!(adapter.begin_generation(&flow, b"request", &mut Vec::new()), None);
        assert_eq!(complete(&mut adapter).0, LocalModelAdapterTerminal::ProviderLost);
    }

    #[cfg(all(target_os = "linux", conduit_prepared_process_layout))]
    fn image_ledger_fixture() -> crate::StdHost {
        let mut host = crate::StdHost::new();
        host.kernel_resources
            .bind_image_bounds(&crate::kernel_preparation::image_test_fixture::bounds())
            .unwrap();
        host
    }

    #[cfg(all(target_os = "linux", conduit_prepared_process_layout))]
    #[test]
    fn prepared_storage_requires_the_whole_charge_and_retains_it_until_drop() {
        use super::super::{Worker, prepared_storage_backing};
        use std::sync::atomic::Ordering;
        let mut flow = placement();
        flow.kind_id = conduit_ai::LLM_GENERATE_FLOW_KIND.into();
        set(&mut flow, "maximum-input-bytes", 8);
        set(&mut flow, "maximum-output-bytes", 1024);
        let owner = finite_adapter_fixture();
        let host = image_ledger_fixture();
        let ledger = &host.kernel_resources;
        let observer = ledger.image_memory_observer();
        let baseline = observer.load(Ordering::Acquire);
        let backing = prepared_storage_backing(&owner, 8, 1024).unwrap();
        let short = ledger.fund_tick_preparation(backing - 1).unwrap();
        assert!(
            Worker::prepare_with_storage(&owner, core::slice::from_ref(&flow), Some(short))
                .is_err()
        );
        assert_eq!(observer.load(Ordering::Acquire), baseline);
        let lease = ledger.fund_tick_preparation(backing).unwrap();
        let mut worker =
            Worker::prepare_with_storage(&owner, core::slice::from_ref(&flow), Some(lease))
                .unwrap();
        assert_eq!(observer.load(Ordering::Acquire), baseline + backing);
        worker.retire();
        assert_eq!(observer.load(Ordering::Acquire), baseline + backing);
        drop(worker);
        assert_eq!(observer.load(Ordering::Acquire), baseline);
    }

    #[cfg(all(target_os = "linux", conduit_prepared_process_layout))]
    #[test]
    #[ignore = "requires an installed local Ollama completion model"]
    fn reviewed_ollama_completes_two_requests_on_one_guarded_worker() {
        let model = std::env::var("PETE_OLLAMA_TEST_MODEL").unwrap();
        let mut adapter = OllamaDiscovery::discover_at(DEFAULT_OLLAMA_ENDPOINT, &model)
            .unwrap()
            .initialize(4096, vec![LocalModelKindProfile::GenerateFlow])
            .unwrap();
        let provider = adapter.offer.identity.model_content_identity.clone();
        let mut flow = placement();
        flow.kind_id = conduit_ai::LLM_GENERATE_FLOW_KIND.into();
        set(&mut flow, "maximum-input-bytes", 256);
        set(&mut flow, "maximum-output-bytes", 4096);
        set(&mut flow, "maximum-work-units", 128);
        use super::super::prepared_storage_backing;
        use std::sync::atomic::Ordering;
        let host = image_ledger_fixture();
        let ledger = &host.kernel_resources;
        let observer = ledger.image_memory_observer();
        let baseline = observer.load(Ordering::Acquire);
        let backing = prepared_storage_backing(&adapter, 256, 4096).unwrap();
        let table = std::sync::Arc::new(vec![flow.clone()]);
        let table_charge = 4096;
        let table_lease = ledger.fund_tick_preparation(table_charge).unwrap();
        let foreign = image_ledger_fixture();
        let foreign_lease = foreign.kernel_resources.fund_tick_preparation(table_charge).unwrap();
        assert!(adapter.prepare_funded_shared_worker(&table, ledger, &foreign_lease).is_err());
        assert_eq!(observer.load(Ordering::Acquire), baseline + table_charge);
        adapter.prepare_funded_shared_worker(&table, ledger, &table_lease).unwrap();
        assert!(adapter.prepare_funded_shared_worker(&table, ledger, &table_lease).is_err());
        assert!(adapter.release_shared_worker(&std::sync::Arc::new(table.as_ref().clone())).is_err());
        assert!(adapter.prepare_background_generation(&[]).is_err());
        drop(table_lease);
        assert!(std::sync::Arc::ptr_eq(
            &table,
            &adapter.generation_worker.as_ref().unwrap().placements
        ));
        assert_eq!(observer.load(Ordering::Acquire), baseline + table_charge + backing);
        let mut output = Vec::with_capacity(4096);
        let context = conduit_ai::encode_generation_context(
            "Reply with only the word stated in the evidence.",
            r#"{"word":"steady"}"#,
        )
        .unwrap();
        let context = std::str::from_utf8(&context).unwrap();
        for prompt in ["Reply with one word: ready.", context] {
            assert_eq!(
                adapter.begin_generation(&flow, prompt.as_bytes(), &mut output),
                None
            );
            let deadline = Instant::now() + Duration::from_secs(30);
            let terminal = loop {
                if let Some(terminal) = adapter.poll_generation(&mut output) {
                    break terminal;
                }
                assert!(Instant::now() < deadline, "local generation did not settle");
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(terminal, LocalModelAdapterTerminal::Produced);
            let response: ModelDerivedResult = serde_json::from_slice(&output).unwrap();
            assert!(!response.payload.is_empty());
            println!(
                "typed-context={} work={}",
                prompt == context,
                response.accounting.work_units
            );
        }
        assert_eq!(
            std::sync::Arc::strong_count(&adapter.generation_worker.as_ref().unwrap().placements),
            3
        );
        adapter.release_shared_worker(&table).unwrap();
        assert!(adapter.generation_worker.is_none());
        assert_eq!(std::sync::Arc::strong_count(&table), 1);
        assert_eq!(observer.load(Ordering::Acquire), baseline);
        println!(
            "retired guarded Ollama worker after two completions; fixed storage lease={backing}; model identity={provider}"
        );
    }

    #[test]
    fn generation_shape_refuses_before_owned_preparation() {
        use super::super::{MAXIMUM_PLACEMENTS, funding_shape};
        let mut flow = placement();
        set(&mut flow, "maximum-input-bytes", 8);
        set(&mut flow, "maximum-output-bytes", 1024);
        let probe = crate::allocation_probe::begin();
        assert_eq!(
            funding_shape(core::iter::repeat_n(&flow, MAXIMUM_PLACEMENTS)),
            Ok((MAXIMUM_PLACEMENTS, 8, 1024))
        );
        assert!(funding_shape(core::iter::repeat_n(&flow, MAXIMUM_PLACEMENTS + 1)).is_err());
        assert_eq!(probe.finish_bytes(), 0);

        let mut flow = placement();
        set(&mut flow, "maximum-input-bytes", 8);
        set(&mut flow, "maximum-output-bytes", u64::MAX);
        let probe = crate::allocation_probe::begin();
        assert!(funding_shape(core::iter::once(&flow)).is_err());
        assert_eq!(probe.finish_bytes(), 0);
    }

    #[test]
    fn shared_worker_retains_exact_table_and_refuses_non_flow_placements() {
        use std::sync::Arc;
        let server = Server::start([Response::Json(FRESH)]);
        let (mut adapter, flow) = fixture(server.endpoint.clone());
        let mut unrelated = flow.clone();
        unrelated.kind_id = conduit_ai::LLM_GENERATE_KIND.into();
        let table = Arc::new(vec![unrelated.clone(), flow.clone()]);
        adapter
            .prepare_shared_background_generation(&table)
            .unwrap();
        assert!(Arc::ptr_eq(
            &table,
            &adapter.generation_worker.as_ref().unwrap().placements
        ));
        let mut output = Vec::new();
        assert_eq!(
            adapter.begin_generation(&unrelated, b"A", &mut output),
            Some(LocalModelAdapterTerminal::Refused)
        );
        assert!(server.requests.try_recv().is_err());
        assert_eq!(adapter.begin_generation(&flow, b"A", &mut output), None);
        let (terminal, output) = complete(&mut adapter);
        assert_eq!(terminal, LocalModelAdapterTerminal::Produced);
        assert!(!output.is_empty());
        adapter.prepare_background_generation(&[]).unwrap();
        assert_eq!(Arc::strong_count(&table), 1);
    }

    #[test]
    fn cancelled_worker_keeps_one_slot_until_cleanup_and_suppresses_late_result() {
        let server = Server::start([Response::Hold(LATE), Response::Json(FRESH)]);
        let (mut adapter, flow) = fixture(server.endpoint.clone());
        #[cfg(target_os = "linux")]
        {
            use super::super::{EFFECT_STACK_BYTES, MAXIMUM_EFFECT_MAPPING_BYTES};
            let worker = adapter.generation_worker.as_ref().unwrap();
            let mapping = worker
                .thread
                .as_ref()
                .unwrap()
                .stack_mapping_bytes()
                .unwrap();
            assert!(mapping > EFFECT_STACK_BYTES as usize);
            assert!(mapping <= MAXIMUM_EFFECT_MAPPING_BYTES as usize);
            assert_eq!(std::sync::Arc::strong_count(&worker.placements), 2);
            println!("Ollama worker guarded mapping={mapping}");
        }

        let mut output = Vec::new();
        assert_eq!(adapter.begin_generation(&flow, b"A", &mut output), None);
        server.request();
        assert_eq!(
            adapter.begin_generation(&flow, b"B", &mut output),
            Some(LocalModelAdapterTerminal::Refused)
        );
        adapter.cancel_generation();
        server.send_late();
        let (terminal, output) = complete(&mut adapter);
        assert_eq!(terminal, LocalModelAdapterTerminal::Cancelled);
        assert!(output.is_empty());
        let mut output = Vec::new();
        assert_eq!(adapter.begin_generation(&flow, b"B", &mut output), None);
        let (terminal, output) = complete(&mut adapter);
        assert_eq!(terminal, LocalModelAdapterTerminal::Produced);
        let response: ModelDerivedResult = serde_json::from_slice(&output).unwrap();
        assert_eq!(response.payload, b"FRESH_B");
    }

    #[test]
    fn replacement_joins_old_worker_and_old_token_cannot_cancel_fresh_work() {
        let server = Server::start([Response::Hold(LATE), Response::Hold(FRESH)]);
        let (mut adapter, flow) = fixture(server.endpoint.clone());
        let old = adapter
            .generation_worker
            .as_ref()
            .unwrap()
            .cancellation
            .clone();
        let mut output = Vec::new();
        assert_eq!(adapter.begin_generation(&flow, b"A", &mut output), None);
        server.request();
        let started = Instant::now();
        adapter
            .prepare_background_generation(core::slice::from_ref(&flow))
            .unwrap();
        assert!(started.elapsed() < Duration::from_secs(2));
        server.closed.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(adapter.begin_generation(&flow, b"B", &mut output), None);
        server.request();
        old.cancel();
        server.send_late();
        let (terminal, output) = complete(&mut adapter);
        assert_eq!(terminal, LocalModelAdapterTerminal::Produced);
        let response: ModelDerivedResult = serde_json::from_slice(&output).unwrap();
        assert_eq!(response.payload, b"FRESH_B");
        assert!(!adapter.offer.limits.cancellation_supported);
    }

    #[test]
    fn repeated_stalled_calls_retire_every_transport_before_reusing_slot() {
        const CALLS: usize = 16;
        let server = Server::start((0..CALLS).map(|_| Response::Hold(LATE)));
        let (mut adapter, flow) = fixture(server.endpoint.clone());
        let mut maximum = Duration::ZERO;
        for sequence in 0..CALLS {
            let mut output = Vec::new();
            assert_eq!(adapter.begin_generation(&flow, b"A", &mut output), None);
            server.request();
            let started = Instant::now();
            adapter.cancel_generation();
            assert_eq!(
                complete(&mut adapter),
                (LocalModelAdapterTerminal::Cancelled, Vec::new())
            );
            assert_eq!(
                server.closed.recv_timeout(Duration::from_secs(2)).unwrap(),
                sequence
            );
            maximum = maximum.max(started.elapsed());
            assert!(adapter.generation_worker.as_ref().unwrap().slot.is_some());
        }
        adapter.prepare_background_generation(&[]).unwrap();
        assert!(adapter.generation_worker.is_none());
        assert!(maximum < Duration::from_secs(2));
        println!(
            "cancelled-transports={CALLS}; maximum-release-ms={}",
            maximum.as_millis()
        );
    }
}
