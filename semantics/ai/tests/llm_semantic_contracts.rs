#[cfg(feature = "plot-catalog")]
use conduit_ai::install_llm_semantic_catalog;
use conduit_ai::{
    llm_contract, llm_semantic_catalog, ConfidencePermille, LlmDeterminismProfile,
    LlmImplementationControl, LlmTerminalOutcome, LlmWorkBounds, ModelDerivedResult, ModelFailure,
    ModelRefusal, ModelResultDisposition, ModelResultInvalidity, ModelResultProvenance,
    ModelWorkAccounting, LLM_CLASSIFY_KIND, LLM_COMPOSE_KIND, LLM_EMBED_KIND, LLM_EXTRACT_KIND,
    LLM_GENERATE_FLOW_KIND, LLM_GENERATE_KIND, LLM_INTERPRET_KIND, LLM_JUDGE_KIND,
    LLM_PRESENT_KIND, LLM_PROPOSE_KIND, LLM_STREAM_GENERATE_KIND,
};
use conduit_core::PortDirection;
use conduit_core::PortTemporal;
use conduit_plot::rust_binding::NativeRustBinding;

fn produced(kind: &str) -> ModelDerivedResult {
    let contract = llm_contract(kind).unwrap();
    let payload = b"deterministic-fixture-result".to_vec();
    ModelDerivedResult {
        provenance: ModelResultProvenance::ModelDerived,
        payload_kind: contract.result_payload_kind.as_str().to_string(),
        accounting: ModelWorkAccounting {
            input_bytes: 128,
            context_items: 2,
            output_bytes: payload.len() as u64,
            work_units: 500,
            history_items: 1,
        },
        payload,
        implementation_identity: "fixture/model-implementation@sha256:01".to_string(),
        request_identity: "request/0001@sha256:02".to_string(),
        run_identity: "run/0001@sha256:03".to_string(),
        confidence: Some(ConfidencePermille::new(850).unwrap()),
        disposition: ModelResultDisposition::Produced,
        determinism: LlmDeterminismProfile::DeterministicValidationFixture,
    }
}

#[test]
fn confidence_and_work_accounting_are_native_values() {
    for value in [0, 1_000] {
        let confidence = ConfidencePermille::new(value).unwrap();
        assert_eq!(*confidence.get(), value);
        assert_eq!(
            ConfidencePermille::from_structured(confidence.into_structured().unwrap()).unwrap(),
            confidence
        );
    }
    assert!(ConfidencePermille::new(1_001).is_err());

    let accounting = ModelWorkAccounting {
        input_bytes: 1,
        context_items: 2,
        output_bytes: 3,
        work_units: 4,
        history_items: 5,
    };
    assert_eq!(
        ModelWorkAccounting::from_structured(accounting.into_structured().unwrap()).unwrap(),
        accounting
    );

    let source = include_str!("../src/model_result.rs");
    assert!(!source.contains("pub struct ConfidencePermille"));
    assert!(!source.contains("pub struct ModelWorkAccounting"));
}

#[test]
fn llm_work_bounds_are_native_and_exactly_bounded() {
    let minimum = LlmWorkBounds::new(1, 0, 1, 1, 0).unwrap();
    let maximum = LlmWorkBounds::new(262_144, 128, 65_536, 1_000_000, 64).unwrap();
    for bounds in [minimum, maximum] {
        assert!(bounds.valid());
        assert_eq!(
            LlmWorkBounds::from_structured(bounds.into_structured().unwrap()).unwrap(),
            bounds
        );
    }
    for invalid in [
        LlmWorkBounds::new(0, 0, 1, 1, 0),
        LlmWorkBounds::new(262_145, 0, 1, 1, 0),
        LlmWorkBounds::new(1, 129, 1, 1, 0),
        LlmWorkBounds::new(1, 0, 65_537, 1, 0),
        LlmWorkBounds::new(1, 0, 1, 1_000_001, 0),
        LlmWorkBounds::new(1, 0, 1, 1, 65),
    ] {
        assert!(invalid.is_err());
    }
    assert!(
        !include_str!("../src/llm_contract.rs").contains(concat!("pub struct ", "LlmWorkBounds"))
    );
}

#[test]
fn streaming_generation_is_a_distinct_closing_delta_flow() {
    let contract = conduit_ai::llm_contract(conduit_ai::LLM_STREAM_GENERATE_KIND).unwrap();
    assert_eq!(contract.inputs[0].temporal, PortTemporal::Value);
    assert_eq!(
        contract.outputs[0].temporal,
        PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        contract.outputs[0].value_kind.as_str(),
        conduit_ai::GENERATED_TEXT_CHUNK_VALUE_KIND
    );
    assert_eq!(contract.limits.max_queue_items, 8);
    assert_eq!(
        conduit_ai::llm_contract(conduit_ai::LLM_GENERATE_KIND)
            .unwrap()
            .outputs[0]
            .temporal,
        PortTemporal::Value
    );
}

#[test]
fn machine_readable_semantic_contracts_have_exact_distinct_fronts() {
    let contracts = llm_semantic_catalog();
    let expected = [
        LLM_GENERATE_KIND,
        LLM_GENERATE_FLOW_KIND,
        LLM_CLASSIFY_KIND,
        LLM_EXTRACT_KIND,
        LLM_EMBED_KIND,
        LLM_INTERPRET_KIND,
        LLM_PROPOSE_KIND,
        LLM_COMPOSE_KIND,
        LLM_JUDGE_KIND,
        LLM_PRESENT_KIND,
        LLM_STREAM_GENERATE_KIND,
        conduit_ai::LLM_STREAM_GENERATE_TURNS_KIND,
    ];
    assert_eq!(contracts.len(), expected.len());
    for (contract, expected_kind) in contracts.iter().zip(expected) {
        assert_eq!(contract.kind_id.as_str(), expected_kind);
        assert_eq!(contract.inputs.len(), 1);
        assert_eq!(contract.outputs.len(), 1);
        assert_eq!(contract.inputs[0].direction, PortDirection::Input);
        assert_eq!(contract.outputs[0].direction, PortDirection::Output);
        assert_ne!(
            contract.inputs[0].value_kind,
            contract.outputs[0].value_kind
        );
        assert!(contract.bounds.valid());
        assert_eq!(contract.terminal_outcomes.len(), 6);
        assert_eq!(contract.excluded_implementation_controls.len(), 7);
    }
    let encoded = serde_json::to_string(&contracts).unwrap();
    for forbidden in [
        "OpenAI",
        "Anthropic",
        "ChatCompletion",
        "function_call",
        "prompt",
        "completion",
    ] {
        assert!(
            !encoded.contains(forbidden),
            "forbidden vocabulary: {forbidden}"
        );
    }
}

#[test]
fn generative_face_is_structured_and_distinct_from_input_interpretation() {
    let present = llm_contract(LLM_PRESENT_KIND).unwrap();
    let interpret = llm_contract(LLM_INTERPRET_KIND).unwrap();
    assert_eq!(
        present.inputs[0].value_kind.as_str(),
        "conduit.face/generative-presenter-input@1"
    );
    assert_eq!(
        present.outputs[0].value_kind.as_str(),
        "conduit.face/generated-manifestation-candidate@2"
    );
    assert_eq!(
        present.kind_contract_revision.as_str(),
        "conduit.llm/present@3"
    );
    assert_ne!(present.kind_id, interpret.kind_id);
    assert_ne!(present.inputs, interpret.inputs);
    assert_ne!(present.outputs, interpret.outputs);
}

#[test]
#[cfg(feature = "plot-catalog")]
fn all_contracts_install_and_check_as_ordinary_provider_free_plots() {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profile = conduit_plot::ProfileCatalog::new();
    install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    for contract in llm_semantic_catalog() {
        let name = contract.kind_id.as_str().replace('/', "-");
        let source = format!("plot {name} {{\n gear: {}\n}}\n", contract.kind_id.as_str());
        let syntax = conduit_plot::parse_syntax_document(&source);
        let checked = conduit_plot::check_syntax_document(&syntax, &startup).unwrap();
        let expanded = conduit_plot::expand_canonical_plot(&checked, &name, &profile).unwrap();
        assert_eq!(expanded.gears[0].kind_id, contract.kind_id);
    }
}

#[test]
fn model_derived_envelope_is_bounded_correlated_and_not_sign_evidence() {
    let contract = llm_contract(LLM_CLASSIFY_KIND).unwrap();
    let result = produced(LLM_CLASSIFY_KIND);
    result.validate(&contract).unwrap();
    let encoded = serde_json::to_string(&result).unwrap();
    assert!(encoded.contains("ModelDerived"));
    assert!(!encoded.contains("SignId"));
    assert_eq!(
        result.disposition.terminal_outcome(),
        LlmTerminalOutcome::Produced
    );
}

#[test]
fn malformed_oversized_and_unsupported_results_fail_distinctly() {
    let contract = llm_contract(LLM_EXTRACT_KIND).unwrap();
    let mut result = produced(LLM_EXTRACT_KIND);
    result.payload_kind = "llm/unrelated-result@1".to_string();
    assert_eq!(
        result.validate(&contract),
        Err(ModelResultInvalidity::UnsupportedPayloadKind)
    );

    let mut result = produced(LLM_EXTRACT_KIND);
    result.accounting.output_bytes = contract.bounds.maximum_output_bytes() + 1;
    assert_eq!(
        result.validate(&contract),
        Err(ModelResultInvalidity::OutputBoundExceeded)
    );

    let mut result = produced(LLM_EXTRACT_KIND);
    result.request_identity.clear();
    assert_eq!(
        result.validate(&contract),
        Err(ModelResultInvalidity::MissingExactIdentity)
    );
}

#[test]
fn refusal_failure_cancellation_and_provider_loss_are_terminal_without_payload() {
    let contract = llm_contract(LLM_JUDGE_KIND).unwrap();
    for disposition in [
        ModelResultDisposition::Refused(ModelRefusal::UnsupportedRequest),
        ModelResultDisposition::Failed(ModelFailure::ImplementationFailure),
        ModelResultDisposition::Cancelled,
        ModelResultDisposition::ProviderLost,
    ] {
        let mut result = produced(LLM_JUDGE_KIND);
        result.payload.clear();
        result.accounting.output_bytes = 0;
        result.disposition = disposition;
        result.validate(&contract).unwrap();
    }
}

#[test]
fn implementation_controls_and_determinism_claims_stay_outside_portable_semantics() {
    let contract = llm_contract(LLM_GENERATE_KIND).unwrap();
    assert!(contract
        .excluded_implementation_controls
        .contains(&LlmImplementationControl::Temperature));
    assert!(contract
        .excluded_implementation_controls
        .contains(&LlmImplementationControl::ProviderFunctionJson));
    assert!(LlmDeterminismProfile::DeterministicValidationFixture
        .permits_semantic_output_equality_claim());
    for profile in [
        LlmDeterminismProfile::SeededImplementationBestEffort,
        LlmDeterminismProfile::StochasticInference,
        LlmDeterminismProfile::ProviderNondeterministic,
    ] {
        assert!(!profile.permits_semantic_output_equality_claim());
    }
}

#[test]
fn exact_revision_and_front_compatibility_rejects_mutation() {
    let expected = llm_contract(LLM_EMBED_KIND).unwrap();
    let mut mutated = expected.clone();
    mutated.result_payload_kind = conduit_core::kind_id("llm/wrong-result@1");
    assert!(!expected.is_exactly_compatible_with(&mutated));
    assert!(expected.is_exactly_compatible_with(&expected));
}

#[test]
fn repeated_generation_uses_an_ordered_turn_event_flow() {
    use conduit_ai::{
        decode_generated_turn_event, encode_generated_text_chunk, encode_generated_turn_event_into,
        GeneratedTextChunk, GeneratedTurnEvent, GENERATED_TURN_EVENT_VALUE_KIND,
        LLM_STREAM_GENERATE_TURNS_KIND, MAXIMUM_GENERATED_TURNS,
        MAXIMUM_GENERATED_TURN_EVENT_BYTES,
    };

    let contract = llm_contract(LLM_STREAM_GENERATE_TURNS_KIND).unwrap();
    assert_eq!(
        contract.inputs[0].temporal,
        PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        contract.outputs[0].temporal,
        PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        contract.outputs[0].value_kind.as_str(),
        GENERATED_TURN_EVENT_VALUE_KIND
    );

    let chunk = GeneratedTextChunk::new(0, "First words.".into()).unwrap();
    let encoded = encode_generated_text_chunk(&chunk).unwrap();
    let mut wire = [0; MAXIMUM_GENERATED_TURN_EVENT_BYTES];
    let length = encode_generated_turn_event_into(2, Some(&encoded), &mut wire).unwrap();
    let GeneratedTurnEvent::Chunk(event) = decode_generated_turn_event(&wire[..length]).unwrap()
    else {
        panic!("expected a chunk")
    };
    assert_eq!(*event.turn(), 2);
    assert_eq!(event.delta(), &chunk);
    let length = encode_generated_turn_event_into(2, None, &mut wire).unwrap();
    let GeneratedTurnEvent::Completed(event) =
        decode_generated_turn_event(&wire[..length]).unwrap()
    else {
        panic!("expected a normal turn completion")
    };
    assert_eq!(*event.turn(), 2);
    assert!(
        encode_generated_turn_event_into(MAXIMUM_GENERATED_TURNS + 1, None, &mut wire).is_err()
    );
    assert!(encode_generated_turn_event_into(2, Some(&[]), &mut wire).is_err());
    assert!(decode_generated_turn_event(&[2, 0, 0]).is_err());
}
