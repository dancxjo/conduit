use super::*;
use crate::{StdHost, StdHostComposition, StdHostConfig};
use conduit_ai::{
    LlmDeterminismProfile, LlmWorkBounds, LocalModelCachePolicy, LocalModelIdentity,
    LocalModelKindProfile, LocalModelLifecycleState, LocalModelLimits, LocalModelOffer,
};
use conduit_core::{
    BootId, HostId, OfferGeneration, PoolRealizationEnvelope, PoolRealizationHealth,
    ResourceBinding, SignId,
};
use conduit_plot::{check_syntax_document, parse_syntax_document, ProfileCatalog, StartupCatalog};
use std::collections::BTreeMap;

struct FakeLocalModel {
    offer: LocalModelOffer,
    terminal: LocalModelAdapterTerminal,
    calls: Vec<String>,
}

impl HostedLocalModelAdapter for FakeLocalModel {
    fn offer(&self) -> &LocalModelOffer {
        &self.offer
    }

    fn current_pool_health(&self) -> PoolRealizationHealth {
        PoolRealizationHealth::Ready
    }

    fn execute(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> LocalModelAdapterTerminal {
        output.clear();
        let encoded = match placement.kind_id.as_str() {
            conduit_ai::LLM_GENERATE_KIND => {
                b"The upstairs temperature is 21 degrees Celsius.".to_vec()
            }
            conduit_ai::LLM_CLASSIFY_KIND => serde_json::to_vec(
                &conduit_ai::FiniteClassification::from_strings(
                    "conduit".into(),
                    vec!["conduit".into(), "other".into()],
                )
                .unwrap(),
            )
            .unwrap(),
            conduit_ai::LLM_EXTRACT_KIND => serde_json::to_vec(
                &conduit_ai::ValidatedExtraction::from_strings(
                    "fixture/subject@1".into(),
                    vec![("subject".into(), "Conduit".into())],
                )
                .unwrap(),
            )
            .unwrap(),
            conduit_ai::LLM_EMBED_KIND => serde_json::to_vec(
                &conduit_ai::FiniteEmbedding::from_values(
                    "fixture/embedding-3@1".into(),
                    vec![0.25, -0.5, 1.0],
                )
                .unwrap(),
            )
            .unwrap(),
            conduit_ai::LLM_INTERPRET_KIND => {
                let request: conduit_ai::InterpretationRequest =
                    serde_json::from_slice(input).unwrap();
                serde_json::to_vec(&conduit_ai::ModelInterpretation {
                    provenance: conduit_ai::InterpretationProvenance::ModelDerived,
                    hypothesis: "carrier loss likely explains peer unreachability".into(),
                    referenced_evidence: request
                        .evidence
                        .iter()
                        .map(|evidence| evidence.sign_id.clone())
                        .collect(),
                    unresolved_evidence: Vec::new(),
                    confidence: Some(conduit_ai::ProfileReportedConfidence::new(700).unwrap()),
                    implications: vec!["seek a fresh carrier observation".into()],
                    disposition: conduit_ai::InterpretationDisposition::Interpreted,
                })
                .unwrap()
            }
            conduit_ai::LLM_PRESENT_KIND => {
                let prepared = super::ollama_present::prepare(input).unwrap();
                super::ollama_present::finish(
                    prepared,
                    r#"{"speech_text_index":0,"presented_thought_text_index":null,"suggested_action_identities":["body.inspect"]}"#,
                    &self.offer.identity,
                    1,
                    false,
                )
                .unwrap()
            }
            _ => return LocalModelAdapterTerminal::Refused,
        };
        let contract = conduit_ai::llm_contract(placement.kind_id.as_str()).unwrap();
        let result = conduit_ai::ModelDerivedResult {
            provenance: conduit_ai::ModelResultProvenance::ModelDerived,
            payload_kind: contract.result_payload_kind.as_str().into(),
            payload: encoded,
            implementation_identity: "fixture-runtime/fixture-model".into(),
            request_identity: "request/fixture".into(),
            run_identity: "run/fixture".into(),
            confidence: None,
            disposition: match self.terminal {
                LocalModelAdapterTerminal::Produced => conduit_ai::ModelResultDisposition::Produced,
                LocalModelAdapterTerminal::Truncated => {
                    conduit_ai::ModelResultDisposition::Truncated
                }
                _ => {
                    self.calls.push(placement.kind_id.as_str().into());
                    return self.terminal;
                }
            },
            determinism: self.offer.determinism,
            accounting: conduit_ai::ModelWorkAccounting {
                input_bytes: input.len() as u64,
                context_items: 1,
                output_bytes: 0,
                work_units: 1,
                history_items: 0,
            },
        };
        let mut result = result;
        result.accounting.output_bytes = result.payload.len() as u64;
        output.extend_from_slice(&serde_json::to_vec(&result).unwrap());
        self.calls.push(placement.kind_id.as_str().into());
        self.terminal
    }
}

fn offer(profiles: Vec<LocalModelKindProfile>) -> LocalModelOffer {
    LocalModelOffer {
        identity: LocalModelIdentity {
            runtime_name: "fixture-runtime".into(),
            runtime_version: "1".into(),
            runtime_build_identity: "fixture-runtime/build-1".into(),
            model_name: "fixture-model".into(),
            model_content_identity: "sha256-fixture".into(),
            architecture: "fixture".into(),
            parameter_profile: "tiny".into(),
            quantization: "exact".into(),
        },
        limits: LocalModelLimits {
            work: LlmWorkBounds::new(4_096, 1, 4_096, 4_096, 0).unwrap(),
            model_bytes: 1,
            admitted_memory_mib: 1,
            compute: conduit_ai::LocalModelComputeNeed {
                minimum_lanes: 1,
                preferred_lanes: 2,
                maximum_lanes: 4,
                minimum_service_guarantee: conduit_core::ComputeServiceGuarantee::Shared,
            },
            maximum_in_flight: 1,
            maximum_queue_items: 4,
            maximum_queue_bytes: 16_384,
            cancellation_supported: true,
            cache_policy: LocalModelCachePolicy::OneLoadedModelUntilShutdown,
        },
        supported_profiles: profiles,
        initialized: true,
        lifecycle: LocalModelLifecycleState::Ready,
        determinism: LlmDeterminismProfile::ProviderNondeterministic,
    }
}

fn config() -> StdHostConfig {
    StdHostConfig {
        host_id: HostId::from("host/local-model-test"),
        boot_id: BootId::from("boot/local-model-test"),
        offer_generation: OfferGeneration(1),
    }
}

struct NoopTimer;

impl crate::TimerAdapter for NoopTimer {
    fn wait(&mut self, _duration: std::time::Duration) {}
}

#[test]
fn active_model_offer_checks_exact_artifact_without_allocating() {
    let active = offer(vec![
        LocalModelKindProfile::Generate,
        LocalModelKindProfile::GenerateFlow,
    ]);
    let advertised = active.capability_offers().unwrap();
    let probe = crate::allocation_probe::begin();
    for capability in &advertised {
        let artifact = capability.implementation.artifact_id.as_str();
        assert_eq!(
            active.offers_artifact(capability.kind_id.as_str(), artifact),
            Ok(true)
        );
        assert_eq!(
            active.offers_artifact(conduit_ai::LLM_EMBED_KIND, artifact),
            Ok(false)
        );
        assert_eq!(
            active.offers_artifact(
                capability.kind_id.as_str(),
                conduit_ai::LOCAL_MODEL_ARTIFACT
            ),
            Ok(false)
        );
    }
    assert_eq!(probe.finish_bytes(), 0);

    let mut inactive = active;
    inactive.initialized = false;
    assert!(
        inactive
            .offers_artifact(
                advertised[0].kind_id.as_str(),
                advertised[0].implementation.artifact_id.as_str()
            )
            .is_err()
    );
}

#[test]
fn only_initialized_adapter_capabilities_enter_the_host_advertisement() {
    let host = StdHost::new_with_local_model(
        config(),
        StdHostComposition::minimal(),
        Box::new(FakeLocalModel {
            offer: offer(vec![
                LocalModelKindProfile::Generate,
                LocalModelKindProfile::ClassifyFiniteLabels,
            ]),
            terminal: LocalModelAdapterTerminal::Produced,
            calls: Vec::new(),
        }),
    )
    .unwrap();
    let local = host
        .advertisement()
        .capabilities
        .iter()
        .filter(|capability| {
            capability.implementation.implementation_id.as_str()
                == conduit_ai::LOCAL_MODEL_IMPLEMENTATION
        })
        .collect::<Vec<_>>();
    assert_eq!(local.len(), 2);
    assert!(host.advertisement().capabilities.iter().any(|capability| {
        capability.implementation.implementation_id.as_str()
            == conduit_std_offers::HOUSE_PROMPT_STD_IMPLEMENTATION
    }));
    assert!(host.advertisement().resources.iter().any(|resource| {
        resource.class_id.as_str() == conduit_ai::LOCAL_MODEL_MEMORY_RESOURCE
            && resource.capacity_units == 1
    }));
    assert!(local.iter().all(|capability| {
        capability
            .implementation
            .artifact_id
            .as_str()
            .contains("sha256-fixture")
    }));

    let mut unready = offer(vec![LocalModelKindProfile::Generate]);
    unready.initialized = false;
    unready.lifecycle = LocalModelLifecycleState::Discovered;
    assert!(StdHost::new_with_local_model(
        config(),
        StdHostComposition::minimal(),
        Box::new(FakeLocalModel {
            offer: unready,
            terminal: LocalModelAdapterTerminal::Produced,
            calls: Vec::new(),
        }),
    )
    .is_err());
}

#[test]
fn selected_model_and_todo_checkpoint_share_one_host_across_checkpoint_generation() {
    use conduit_core::{
        kind_id, ResourceAccessMode, ResourceContentRequirement, ResourceRetention,
        ResourceSemanticIdentity, ResourceSharing, ResourceVersionIdentity,
    };

    let root = std::env::temp_dir().join(format!(
        "conduit-todo-model-composition-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let content = |access, version| ResourceContentRequirement {
        identity: ResourceSemanticIdentity::from_digest([1; 32]),
        version: ResourceVersionIdentity::from_digest([version; 32]),
        content_profile: kind_id("conduit.todo/checkpoint-envelope@1"),
        maximum_bytes: conduit_std_offers::TODO_CHECKPOINT_MAX_BYTES,
        maximum_items: 1,
        retention: ResourceRetention::ExternalDurable,
        sharing: ResourceSharing::SingleWriterPublished,
        access,
        generation_slots: 1,
        reader_leases: 1,
        publication_slots: if access == ResourceAccessMode::WriteCandidatePublish {
            1
        } else {
            0
        },
        sensitive: false,
    };
    let mut host = StdHost::new_for_todo_checkpoint_with_local_model(
        config(),
        &root,
        content(ResourceAccessMode::WriteCandidatePublish, 1),
        Box::new(FakeLocalModel {
            offer: offer(vec![LocalModelKindProfile::PresentSemanticFront]),
            terminal: LocalModelAdapterTerminal::Produced,
            calls: Vec::new(),
        }),
    )
    .unwrap();
    let selected_model_capability = host
        .advertisement()
        .capabilities
        .iter()
        .find(|capability| {
            capability.implementation.implementation_id.as_str()
                == conduit_ai::LOCAL_MODEL_IMPLEMENTATION
        })
        .unwrap()
        .clone();
    assert!(host
        .advertisement()
        .resources
        .iter()
        .any(|resource| { resource.pool_id.as_str() == "std/todo-checkpoint" }));
    assert!(host
        .advertisement()
        .resources
        .iter()
        .any(|resource| { resource.class_id.as_str() == conduit_ai::LOCAL_MODEL_MEMORY_RESOURCE }));
    host.transition_todo_checkpoint_offer(&root, content(ResourceAccessMode::ReadPublished, 2))
        .unwrap();
    assert!(host
        .advertisement()
        .capabilities
        .contains(&selected_model_capability));
    assert_eq!(host.advertisement().offer_generation, OfferGeneration(2));
    assert!(host.local_model.is_some());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn local_model_pool_observation_binds_current_provider_and_resource_truth() {
    let host = StdHost::new_with_local_model(
        config(),
        StdHostComposition::minimal(),
        Box::new(FakeLocalModel {
            offer: offer(vec![LocalModelKindProfile::Generate]),
            terminal: LocalModelAdapterTerminal::Produced,
            calls: Vec::new(),
        }),
    )
    .unwrap();
    let advertisement = host.advertisement();
    let capability = advertisement
        .capabilities
        .iter()
        .find(|capability| {
            capability.implementation.implementation_id.as_str()
                == conduit_ai::LOCAL_MODEL_IMPLEMENTATION
        })
        .unwrap();
    let resources = advertisement
        .resources
        .iter()
        .map(|offer| ResourceBinding {
            pool_id: offer.pool_id.clone(),
            class_id: offer.class_id.clone(),
            units: 1,
            protected: None,
            compute: None,
            content: None,
        })
        .collect::<Vec<_>>();
    let realization = PoolRealizationEnvelope {
        host_id: advertisement.host_id.clone(),
        boot_id: advertisement.boot_id.clone(),
        offer_generation: advertisement.offer_generation,
        capability_id: capability.capability_id.clone(),
        implementation_id: capability.implementation.implementation_id.clone(),
        artifact_id: capability.implementation.artifact_id.clone(),
        member_capacity: 1,
        resources,
        admitted_lines: vec![],
    };
    let resource_sign_ids = realization
        .resources
        .iter()
        .enumerate()
        .map(|(index, _)| SignId::from(format!("sign/resource/{index}")))
        .collect::<Vec<_>>();
    let observation = host
        .observe_local_model_pool_realization(
            &realization,
            SignId::from("sign/provider/current"),
            &resource_sign_ids,
        )
        .unwrap();
    assert_eq!(observation.health, PoolRealizationHealth::Ready);
    assert!(observation.is_current_for(&realization));
    assert_eq!(observation.resources.len(), realization.resources.len());
    assert!(observation.resources.iter().all(|resource| {
        resource.unreserved_units > 0
            && resource.utilized_units == 0
            && resource.host_id == advertisement.host_id
            && resource.boot_id == advertisement.boot_id
    }));

    let mut stale = realization;
    stale.boot_id = BootId::from("boot/restarted");
    assert!(host
        .observe_local_model_pool_realization(
            &stale,
            SignId::from("sign/provider/stale"),
            &resource_sign_ids,
        )
        .is_err());
}

#[test]
fn planned_generation_flow_accounts_for_retained_provider_metadata() {
    let host = StdHost::new_with_local_model(
        config(),
        StdHostComposition::minimal(),
        Box::new(FakeLocalModel {
            offer: offer(vec![LocalModelKindProfile::GenerateFlow]),
            terminal: LocalModelAdapterTerminal::Produced,
            calls: Vec::new(),
        }),
    )
    .unwrap();
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profiles).unwrap();
    let source = "plot generation (\n >> request: llm/generation-request@1...|\n result: llm/generated-result@1...| >>\n) {\n model: llm/generate-flow\n request >> model.request\n model.result >> result\n}\n";
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authoring =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "generation", &profiles)
            .unwrap();
    let plan = host.plan_expanded_local(&authoring.expanded).unwrap();
    assert_eq!(plan.fragments.len(), 1);
    assert_eq!(plan.fragments[0].placements.len(), 1);
    crate::installed_std::InstalledRemoteFragment::prove_provider_placement_backing(&plan.fragments[0]);
}

#[test]
fn ordinary_plot_planning_selects_only_the_exact_local_model_offer() {
    let host = StdHost::new_with_local_model(
        config(),
        StdHostComposition::minimal(),
        Box::new(FakeLocalModel {
            offer: offer(vec![LocalModelKindProfile::Generate]),
            terminal: LocalModelAdapterTerminal::Produced,
            calls: Vec::new(),
        }),
    )
    .unwrap();
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profiles).unwrap();
    let source = "plot generation (\n request: llm/generation-request@1 >> result: llm/generated-result@1\n) {\n model: llm/generate\n request >> model.request\n model.result >> result\n}\n";
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authoring =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "generation", &profiles)
            .unwrap();
    let plan = host.plan_expanded_local(&authoring.expanded).unwrap();
    assert_eq!(plan.fragments.len(), 1);
    assert_eq!(plan.fragments[0].placements.len(), 1);
    let placement = &plan.fragments[0].placements[0];
    assert_eq!(placement.kind_id.as_str(), conduit_ai::LLM_GENERATE_KIND);
    assert_eq!(
        placement.implementation_id.as_str(),
        conduit_ai::LOCAL_MODEL_IMPLEMENTATION
    );
    assert!(placement.artifact_id.as_str().contains("sha256-fixture"));

    let mut admitted_adapter = FakeLocalModel {
        offer: offer(vec![LocalModelKindProfile::Generate]),
        terminal: LocalModelAdapterTerminal::Produced,
        calls: Vec::new(),
    };
    let mut operation_started = false;
    let mut output = Vec::new();
    assert_eq!(
        crate::local_model_pool_member::execute_pool_member_once(
            Some(&mut admitted_adapter),
            placement,
            &mut operation_started,
            b"Where is the temperature?",
            &mut output,
        ),
        LocalModelAdapterTerminal::Produced
    );
    assert!(!output.is_empty());
    assert_eq!(admitted_adapter.calls.len(), 1);
    assert_eq!(
        crate::local_model_pool_member::execute_pool_member_once(
            Some(&mut admitted_adapter),
            placement,
            &mut operation_started,
            b"do not replay",
            &mut output,
        ),
        LocalModelAdapterTerminal::Refused
    );
    assert!(output.is_empty());
    assert_eq!(admitted_adapter.calls.len(), 1);

    let classify = conduit_ai::llm_contract(conduit_ai::LLM_CLASSIFY_KIND).unwrap();
    let unsupported = format!(
        "plot classification (\n request: {} >> result: {}\n) {{\n model: {}\n request >> model.request\n model.result >> result\n}}\n",
        classify.inputs[0].value_kind.as_str(),
        classify.outputs[0].value_kind.as_str(),
        conduit_ai::LLM_CLASSIFY_KIND,
    );
    let checked = check_syntax_document(&parse_syntax_document(&unsupported), &startup).unwrap();
    let authoring =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "classification", &profiles)
            .unwrap();
    assert!(host.plan_expanded_local(&authoring.expanded).is_err());
}

#[test]
fn house_prompt_projection_plans_the_exact_std_realization() {
    let host = StdHost::new_with_local_model(
        config(),
        StdHostComposition::minimal(),
        Box::new(FakeLocalModel {
            offer: offer(vec![LocalModelKindProfile::Generate]),
            terminal: LocalModelAdapterTerminal::Produced,
            calls: Vec::new(),
        }),
    )
    .unwrap();
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_tongues::install_house_conversation_catalog(&mut startup, &mut profiles).unwrap();
    let source = "plot prompt-only (\n >> detection: AddressDetection\n >> context: HouseContext\n request_value: llm/generation-request@1 >>\n) {\n request: house/context-to-prompt\n detection >> request.detection\n context >> request.context\n request.request >> request_value\n}\n";
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "prompt-only", &profiles)
            .unwrap();
    let plan = host.plan_expanded_local(&authored.expanded).unwrap();
    let placements = &plan.fragments[0].placements;
    assert_eq!(placements.len(), 1);
    assert!(placements.iter().any(|placement| {
        placement.implementation_id.as_str() == conduit_std_offers::HOUSE_PROMPT_STD_IMPLEMENTATION
    }));
}

fn plan_and_play(profile: LocalModelKindProfile) {
    let local_offer = offer(vec![profile]);
    let contract = conduit_ai::llm_contract(profile.kind()).unwrap();
    let mut host = StdHost::new_with_local_model_capabilities(
        config(),
        StdHostComposition::minimal(),
        Box::new(FakeLocalModel {
            offer: local_offer,
            terminal: LocalModelAdapterTerminal::Produced,
            calls: Vec::new(),
        }),
        vec![
            crate::installed_std::test_local_model_io::source_offer(
                contract.inputs[0].value_kind.as_str(),
            ),
            crate::installed_std::test_local_model_io::sink_offer(
                contract.outputs[0].value_kind.as_str(),
            ),
        ],
    )
    .unwrap();

    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profiles).unwrap();
    crate::installed_std::test_local_model_io::install_catalog(
        &mut startup,
        &mut profiles,
        contract.inputs[0].value_kind.as_str(),
        contract.outputs[0].value_kind.as_str(),
    );
    let source = format!(
        "plot run {{\n source: conduit-test/local-model-request\n model: {}(4096, 1, 4096, 4096, 0)\n sink: conduit-test/local-model-result\n source.value >> model.request\n model.result >> sink.value\n}}\n",
        profile.kind()
    );
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let expanded = conduit_plot::expand_canonical_plot(&checked, "run", &profiles).unwrap();
    let hosts = vec![host.advertisement().clone()];
    let placements = conduit_planner::default_expanded_placements(&expanded, &hosts).unwrap();
    let connection_bases = BTreeMap::new();
    let line_candidates = BTreeMap::new();
    let plan = conduit_planner::plan_expanded_canonical_with_options(
        &expanded,
        &hosts,
        &placements,
        &[conduit_core::BaseImplementationId::from(
            "conduit.base/local@1",
        )],
        conduit_planner::PlanningOptions {
            connection_bases: &connection_bases,
            line_candidates: &line_candidates,
            connection_item_capacity: 1,
            connection_byte_capacity: 4_096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
    )
    .unwrap();
    let report = host
        .run_fragment_to(plan.fragments[0].clone(), &mut Vec::new(), &mut NoopTimer)
        .unwrap();
    assert!(report.kernel.is_some());
}

#[test]
fn all_six_l3_profiles_execute_through_ordinary_plan_and_play() {
    plan_and_play(LocalModelKindProfile::Generate);
    plan_and_play(LocalModelKindProfile::ClassifyFiniteLabels);
    plan_and_play(LocalModelKindProfile::ExtractValidatedInfo);
    plan_and_play(LocalModelKindProfile::EmbedFiniteVector);
    plan_and_play(LocalModelKindProfile::InterpretSignEvidence);
    plan_and_play(LocalModelKindProfile::PresentSemanticFront);
}

#[cfg(feature = "local-model-proof")]
#[test]
fn checked_house_plot_executes_through_the_ordinary_local_model_play() {
    let mut capabilities =
        crate::installed_std::test_local_model_io::house_source_offers().to_vec();
    capabilities.push(crate::installed_std::recorded_speech_back::offer());
    capabilities.push(crate::installed_std::test_local_model_io::house_text_sink_offer());
    let mut host = StdHost::new_with_local_model_capabilities(
        config(),
        StdHostComposition::minimal(),
        Box::new(FakeLocalModel {
            offer: offer(vec![LocalModelKindProfile::Generate]),
            terminal: LocalModelAdapterTerminal::Produced,
            calls: Vec::new(),
        }),
        capabilities,
    )
    .unwrap();
    let (plan_id, completed) = crate::local_model_proof::run_house(
        &mut host,
        &crate::hosted_language::tests::request("language/english"),
    )
    .unwrap();
    assert!(!plan_id.is_empty());
    assert!(completed);
}

#[path = "runtime_cost_sampling_tests.rs"]
mod runtime_cost_sampling;
