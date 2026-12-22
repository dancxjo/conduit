use super::*;
struct FixtureAdapter {
    offer: conduit_ai::LocalModelOffer,
    calls_and_output_bound: Arc<Mutex<(usize, u64)>>,
    result: Vec<u8>,
    terminal: LocalModelAdapterTerminal,
    stream: std::collections::VecDeque<crate::hosted_local_model::LocalModelStreamStep>,
}
impl HostedLocalModelAdapter for FixtureAdapter {
    fn offer(&self) -> &conduit_ai::LocalModelOffer {
        &self.offer
    }
    fn current_pool_health(&self) -> PoolRealizationHealth {
        PoolRealizationHealth::Ready
    }
    fn begin_stream_step(
        &mut self,
        _: &PlannedGear,
        _: &[u8],
    ) -> Option<crate::hosted_local_model::LocalModelStreamStep> {
        None
    }
    fn poll_stream_step(&mut self) -> Option<crate::hosted_local_model::LocalModelStreamStep> {
        self.stream.pop_front()
    }
    fn execute(
        &mut self,
        placement: &PlannedGear,
        _: &[u8],
        output: &mut Vec<u8>,
    ) -> LocalModelAdapterTerminal {
        let mut state = self.calls_and_output_bound.lock().unwrap();
        state.0 += 1;
        state.1 = placement
            .configuration
            .iter()
            .find_map(|entry| match &entry.value {
                ConfigurationValue::U64(value) if entry.key == "maximum-output-bytes" => {
                    Some(*value)
                }
                _ => None,
            })
            .unwrap();
        output.clear();
        output.extend_from_slice(&self.result);
        self.terminal
    }
}
pub(super) struct NativeFixture {
    pub(super) host: StdHost,
    pub(super) gear: conduit_plot::CheckedGear,
    pub(super) plan: Plan,
    pub(super) selection: PoolSelectionEvidence,
    pub(super) consumer: PlacementId,
    pub(super) state: Arc<Mutex<(usize, u64)>>,
}
pub(super) fn native_fixture() -> NativeFixture {
    native_fixture_for_terminal(LocalModelAdapterTerminal::Produced)
}
pub(super) fn native_fixture_for_terminal(terminal: LocalModelAdapterTerminal) -> NativeFixture {
    native_fixture_with_stream(terminal, None)
}
pub(super) fn native_fixture_with_stream(
    terminal: LocalModelAdapterTerminal,
    steps: Option<Vec<crate::hosted_local_model::LocalModelStreamStep>>,
) -> NativeFixture {
    use conduit_ai::*;
    let streaming = steps.is_some();
    let state = Arc::new(Mutex::new((0, 0)));
    let model = LocalModelOffer {
        identity: LocalModelIdentity {
            runtime_name: "fixture".into(),
            runtime_version: "1".into(),
            runtime_build_identity: "fixture/build@1".into(),
            model_name: "fixture".into(),
            model_content_identity: "fixture/content@1".into(),
            architecture: "fixture".into(),
            parameter_profile: "tiny".into(),
            quantization: "exact".into(),
        },
        limits: LocalModelLimits {
            work: LlmWorkBounds::new(4096, 1, 4096, 4096, 0).unwrap(),
            model_bytes: 1,
            admitted_memory_mib: 1,
            compute: LocalModelComputeNeed {
                minimum_lanes: 1,
                preferred_lanes: 2,
                maximum_lanes: 4,
                minimum_service_guarantee: ComputeServiceGuarantee::Shared,
            },
            maximum_in_flight: 1,
            maximum_queue_items: 4,
            maximum_queue_bytes: 16384,
            cancellation_supported: true,
            cache_policy: LocalModelCachePolicy::OneLoadedModelUntilShutdown,
        },
        supported_profiles: vec![if streaming {
            LocalModelKindProfile::StreamGenerate
        } else {
            LocalModelKindProfile::Generate
        }],
        initialized: true,
        lifecycle: LocalModelLifecycleState::Ready,
        determinism: LlmDeterminismProfile::ProviderNondeterministic,
    };
    let contract = llm_contract(LLM_GENERATE_KIND).unwrap();
    let result = ModelDerivedResult {
        provenance: ModelResultProvenance::ModelDerived,
        payload_kind: contract.result_payload_kind.as_str().into(),
        payload: b"result".to_vec(),
        implementation_identity: "fixture/native-adapter".into(),
        request_identity: "fixture/request".into(),
        run_identity: "fixture/run".into(),
        confidence: None,
        disposition: ModelResultDisposition::Produced,
        determinism: model.determinism,
        accounting: ModelWorkAccounting {
            input_bytes: 7,
            context_items: 1,
            output_bytes: 6,
            work_units: 1,
            history_items: 0,
        },
    };
    result.validate(&contract).unwrap();
    let result = serde_json::to_vec(&result).unwrap();
    native_with_adapter(
        Box::new(FixtureAdapter {
            offer: model,
            calls_and_output_bound: state.clone(),
            result,
            terminal,
            stream: steps.unwrap_or_default().into(),
        }),
        streaming,
        state,
    )
}

pub(super) fn native_with_adapter(
    adapter: Box<dyn HostedLocalModelAdapter>,
    streaming: bool,
    state: Arc<Mutex<(usize, u64)>>,
) -> NativeFixture {
    use conduit_ai::install_llm_semantic_catalog;
    let host = StdHost::new_with_local_model(
        StdHostConfig {
            host_id: "host/worker".into(),
            boot_id: "boot/worker".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
        adapter,
    )
    .unwrap();
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    install_llm_semantic_catalog(&mut startup, &mut profiles).unwrap();
    let source = "plot fixture (\n request: llm/generation-request@1 >> result: llm/generated-result@1\n) {\n model: llm/generate(maximum-input-bytes = 4096, maximum-context-items = 1, maximum-output-bytes = 1024, maximum-work-units = 4096, maximum-history-items = 0)\n request >> model.request\n model.result >> result\n}\n";
    let source = if streaming {
        stream_timing::SOURCE
    } else {
        source
    };
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(source), &startup)
            .unwrap();
    let authoring =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "fixture", &profiles).unwrap();
    let gear = authoring.expanded.gears[0].clone();
    let native = host.plan_expanded_local(&authoring.expanded).unwrap();
    let placement = &native.fragments[0].placements[0];
    // Reuse the explicit two-Host session Plan fixture. Only this native
    // member's Fore/offer/resource facts change; its Lines remain fixtures.
    let (mut plan, mut selection, consumer) = crate::pool_member_sessions::tests::exact_plan();
    for fragment in &mut plan.fragments {
        let pool = &mut fragment.shared_pools[0];
        pool.member_front = gear.checked_front();
        pool.member_limits.queue_byte_capacity = 4096;
        let envelope = &mut pool.realization_envelope[0];
        envelope.capability_id = placement.capability_id.clone();
        envelope.implementation_id = placement.implementation_id.clone();
        envelope.artifact_id = placement.artifact_id.clone();
        envelope.resources = placement.resources.clone();
        for line in &mut envelope.admitted_lines {
            line.binding.limits.maximum_payload_bytes = 4096;
            line.binding.limits.maximum_buffered_bytes = 4096;
            line.binding.limits.maximum_frame_bytes = 8192;
        }
    }
    plan = seal_plan(
        PlotIdentity {
            source_document_id: plan.source_document_id.clone(),
            checked_plot_id: plan.checked_plot_id.clone(),
            expanded_plot_id: plan.expanded_plot_id.clone(),
        },
        plan.fragments,
    );
    selection.plan_id = plan.plan_id.clone();
    assert!(verify_plan(&plan));
    NativeFixture {
        host,
        gear,
        plan,
        selection,
        consumer,
        state,
    }
}
