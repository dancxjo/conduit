use alloc::{format, vec, vec::Vec};
use conduit_core::{
    kind_id, port_id, CapabilityLimits, ConfigurationValue, KindConfigurationField,
    KindConfigurationRule, KindId, KindIdentity, PortDescriptor, PortDirection, PortTemporal,
};
use serde::{Deserialize, Serialize};

use crate::{LlmDeterminismProfile, LlmImplementationControl, LlmTerminalOutcome, LlmWorkBounds};

pub const LLM_GENERATE_KIND: &str = "llm/generate";
pub const LLM_GENERATE_REPLY_EVENTS_KIND: &str = "llm/generate-reply-events";
pub const LLM_STREAM_GENERATE_KIND: &str = "llm/generate-stream";
pub const PROVIDER_LOSS_AS_RESULT_PARAMETER: &str = "provider-loss-as-result";
pub const LLM_GENERATE_FLOW_KIND: &str = "llm/generate-flow";
pub const LLM_CLASSIFY_KIND: &str = "llm/classify";
pub const LLM_EXTRACT_KIND: &str = "llm/extract";
pub const LLM_EMBED_KIND: &str = "llm/embed";
pub const LLM_INTERPRET_KIND: &str = "llm/interpret";
pub const LLM_PROPOSE_KIND: &str = "llm/propose";
pub const LLM_COMPOSE_KIND: &str = "llm/compose";
pub const LLM_JUDGE_KIND: &str = "llm/judge";
pub const LLM_PRESENT_KIND: &str = "llm/present";

pub const MAXIMUM_LLM_INPUT_BYTES: u64 = 262_144;
pub const MAXIMUM_LLM_CONTEXT_ITEMS: u64 = 128;
pub const MAXIMUM_LLM_OUTPUT_BYTES: u64 = 65_536;
pub const MAXIMUM_LLM_WORK_UNITS: u64 = 1_000_000;
pub const MAXIMUM_LLM_HISTORY_ITEMS: u64 = 64;
pub const MAXIMUM_LLM_CATALOG_KINDS: usize = 12;

pub const GENERATION_REQUEST_VALUE_KIND: &str = "llm/generation-request@1";
pub const GENERATED_RESULT_VALUE_KIND: &str = "llm/generated-result@1";
pub const GENERATED_TEXT_CHUNK_VALUE_KIND: &str = "llm/generated-text-chunk@1";
const CLASSIFICATION_REQUEST: &str = "llm/classification-request@1";
const CLASSIFICATION_RESULT: &str = "llm/classification-result@1";
const EXTRACTION_REQUEST: &str = "llm/extraction-request@1";
const EXTRACTION_RESULT: &str = "llm/extraction-result@1";
const EMBEDDING_REQUEST: &str = "llm/embedding-request@1";
const EMBEDDING_RESULT: &str = "llm/embedding-result@1";
const INTERPRETATION_REQUEST: &str = "llm/interpretation-request@1";
const INTERPRETATION_RESULT: &str = "llm/interpretation-result@1";
const PROPOSAL_REQUEST: &str = "llm/proposal-request@1";
const PROPOSAL_RESULT: &str = "llm/proposal-result@1";
const COMPOSITION_REQUEST: &str = "llm/composition-request@1";
const COMPOSITION_RESULT: &str = "llm/composition-result@1";
const JUDGMENT_REQUEST: &str = "llm/judgment-request@1";
const JUDGMENT_RESULT: &str = "llm/judgment-result@1";
pub const GENERATIVE_PRESENTER_INPUT_VALUE_KIND: &str = "conduit.face/generative-presenter-input@1";
pub const GENERATED_MANIFESTATION_VALUE_KIND: &str =
    "conduit.face/generated-manifestation-candidate@2";

impl LlmDeterminismProfile {
    pub const fn permits_semantic_output_equality_claim(self) -> bool {
        matches!(self, Self::DeterministicValidationFixture)
    }
}

impl LlmWorkBounds {
    pub fn reviewed_default() -> Self {
        Self::new(
            MAXIMUM_LLM_INPUT_BYTES,
            MAXIMUM_LLM_CONTEXT_ITEMS,
            MAXIMUM_LLM_OUTPUT_BYTES,
            MAXIMUM_LLM_WORK_UNITS,
            MAXIMUM_LLM_HISTORY_ITEMS,
        )
        .expect("reviewed LLM work bounds satisfy their native constraints")
    }

    pub const fn valid(self) -> bool {
        self.maximum_input_bytes() > 0
            && self.maximum_input_bytes() <= MAXIMUM_LLM_INPUT_BYTES
            && self.maximum_context_items() <= MAXIMUM_LLM_CONTEXT_ITEMS
            && self.maximum_output_bytes() > 0
            && self.maximum_output_bytes() <= MAXIMUM_LLM_OUTPUT_BYTES
            && self.maximum_work_units() > 0
            && self.maximum_work_units() <= MAXIMUM_LLM_WORK_UNITS
            && self.maximum_history_items() <= MAXIMUM_LLM_HISTORY_ITEMS
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmSemanticContract {
    pub kind_id: KindId,
    pub kind_contract_revision: KindIdentity,
    pub inputs: Vec<PortDescriptor>,
    pub outputs: Vec<PortDescriptor>,
    pub result_payload_kind: KindId,
    pub bounds: LlmWorkBounds,
    pub terminal_outcomes: [LlmTerminalOutcome; 6],
    pub excluded_implementation_controls: [LlmImplementationControl; 7],
    pub limits: CapabilityLimits,
}

impl LlmSemanticContract {
    pub fn is_exactly_compatible_with(&self, offered: &Self) -> bool {
        self.kind_id == offered.kind_id
            && self.kind_contract_revision == offered.kind_contract_revision
            && self.inputs == offered.inputs
            && self.outputs == offered.outputs
            && self.result_payload_kind == offered.result_payload_kind
            && self.bounds == offered.bounds
    }

    pub fn into_capability_contract(self) -> conduit_core::Kind {
        let bounds = self.bounds;
        let recoverable_flow = self.kind_id.as_str() == LLM_GENERATE_FLOW_KIND;
        let mut contract = conduit_core::Kind {
            startup_parameters: [
                "maximum-input-bytes",
                "maximum-context-items",
                "maximum-output-bytes",
                "maximum-work-units",
                "maximum-history-items",
            ]
            .into_iter()
            .map(|name| conduit_core::FrontStartupParameter {
                name: name.into(),
                value_type: conduit_core::kind_id("value/count"),
                has_default: true,
            })
            .collect(),
            shorthand: None,
            kind_id: self.kind_id,
            kind_contract_revision: self.kind_contract_revision,
            inputs: self.inputs,
            outputs: self.outputs,
            configuration: vec![
                bound("maximum-input-bytes", bounds.maximum_input_bytes()),
                bound("maximum-context-items", bounds.maximum_context_items()),
                bound("maximum-output-bytes", bounds.maximum_output_bytes()),
                bound("maximum-work-units", bounds.maximum_work_units()),
                bound("maximum-history-items", bounds.maximum_history_items()),
            ],
            semantic_laws: Default::default(),
            limits: self.limits,
        };
        if recoverable_flow {
            contract
                .startup_parameters
                .push(conduit_core::FrontStartupParameter {
                    name: PROVIDER_LOSS_AS_RESULT_PARAMETER.into(),
                    value_type: kind_id("value/count"),
                    has_default: true,
                });
            let mut policy = bound(PROVIDER_LOSS_AS_RESULT_PARAMETER, 1);
            policy.default_value = ConfigurationValue::U64(0);
            contract.configuration.push(policy);
        }
        contract
    }
}

fn bound(key: &str, maximum: u64) -> KindConfigurationField {
    KindConfigurationField {
        key: key.into(),
        default_value: ConfigurationValue::U64(maximum),
        rule: KindConfigurationRule::U64Range {
            minimum: 0,
            maximum,
        },
    }
}

pub fn llm_semantic_catalog() -> [LlmSemanticContract; MAXIMUM_LLM_CATALOG_KINDS] {
    [
        contract(
            LLM_GENERATE_KIND,
            GENERATION_REQUEST_VALUE_KIND,
            GENERATED_RESULT_VALUE_KIND,
        ),
        flow_contract(
            LLM_GENERATE_FLOW_KIND,
            GENERATION_REQUEST_VALUE_KIND,
            GENERATED_RESULT_VALUE_KIND,
        ),
        contract(
            LLM_CLASSIFY_KIND,
            CLASSIFICATION_REQUEST,
            CLASSIFICATION_RESULT,
        ),
        contract(LLM_EXTRACT_KIND, EXTRACTION_REQUEST, EXTRACTION_RESULT),
        contract(LLM_EMBED_KIND, EMBEDDING_REQUEST, EMBEDDING_RESULT),
        contract(
            LLM_INTERPRET_KIND,
            INTERPRETATION_REQUEST,
            INTERPRETATION_RESULT,
        ),
        contract(LLM_PROPOSE_KIND, PROPOSAL_REQUEST, PROPOSAL_RESULT),
        contract(LLM_COMPOSE_KIND, COMPOSITION_REQUEST, COMPOSITION_RESULT),
        contract(LLM_JUDGE_KIND, JUDGMENT_REQUEST, JUDGMENT_RESULT),
        present_contract(),
        stream_contract(),
        flow_contract(
            LLM_GENERATE_REPLY_EVENTS_KIND,
            GENERATION_REQUEST_VALUE_KIND,
            crate::GENERATED_REPLY_EVENT_VALUE_KIND,
        ),
    ]
}

fn stream_contract() -> LlmSemanticContract {
    let mut contract = contract(
        LLM_STREAM_GENERATE_KIND,
        GENERATION_REQUEST_VALUE_KIND,
        GENERATED_TEXT_CHUNK_VALUE_KIND,
    );
    contract.kind_contract_revision = KindIdentity::from("conduit.llm/generate-stream@1");
    contract.outputs[0].temporal = PortTemporal::Flow { closes: true };
    contract.limits.max_queue_items = 8;
    contract
}

fn present_contract() -> LlmSemanticContract {
    let mut contract = contract(
        LLM_PRESENT_KIND,
        GENERATIVE_PRESENTER_INPUT_VALUE_KIND,
        GENERATED_MANIFESTATION_VALUE_KIND,
    );
    contract.kind_contract_revision = KindIdentity::from("conduit.llm/present@3");
    contract
}

/// Compare the installed generation Flow's exact Fore without owning a new catalog.
pub fn generation_flow_fore_matches(
    revision: &KindIdentity,
    inputs: &[PortDescriptor],
    outputs: &[PortDescriptor],
) -> bool {
    let matches_port = |port: &PortDescriptor, name, kind, direction| {
        port.port_id.as_str() == name
            && port.value_kind.as_str() == kind
            && port.direction == direction
            && port.temporal == (PortTemporal::Flow { closes: true })
            && port.abnormal_kind.is_none()
    };
    revision
        .as_str()
        .strip_prefix("conduit.")
        .and_then(|revision| revision.strip_suffix("@1"))
        == Some(LLM_GENERATE_FLOW_KIND)
        && matches!(inputs, [port] if matches_port(
            port, "request", GENERATION_REQUEST_VALUE_KIND, PortDirection::Input,
        ))
        && matches!(outputs, [port] if matches_port(
            port, "result", GENERATED_RESULT_VALUE_KIND, PortDirection::Output,
        ))
}

pub fn llm_contract(kind: &str) -> Option<LlmSemanticContract> {
    llm_semantic_catalog()
        .into_iter()
        .find(|contract| contract.kind_id.as_str() == kind)
}

fn contract(kind: &str, request_kind: &str, result_kind: &str) -> LlmSemanticContract {
    contract_with_temporal(kind, request_kind, result_kind, PortTemporal::Value)
}

fn flow_contract(kind: &str, request_kind: &str, result_kind: &str) -> LlmSemanticContract {
    contract_with_temporal(
        kind,
        request_kind,
        result_kind,
        PortTemporal::Flow { closes: true },
    )
}

fn contract_with_temporal(
    kind: &str,
    request_kind: &str,
    result_kind: &str,
    temporal: PortTemporal,
) -> LlmSemanticContract {
    let bounds = LlmWorkBounds::reviewed_default();
    LlmSemanticContract {
        kind_id: kind_id(kind),
        kind_contract_revision: KindIdentity::from(format!("conduit.{kind}@1")),
        inputs: vec![port_with_temporal(
            "request",
            request_kind,
            PortDirection::Input,
            temporal,
        )],
        outputs: vec![port_with_temporal(
            "result",
            result_kind,
            PortDirection::Output,
            temporal,
        )],
        result_payload_kind: kind_id(result_kind),
        bounds,
        terminal_outcomes: [
            LlmTerminalOutcome::Produced,
            LlmTerminalOutcome::Truncated,
            LlmTerminalOutcome::Refused,
            LlmTerminalOutcome::Failed,
            LlmTerminalOutcome::Cancelled,
            LlmTerminalOutcome::ProviderLost,
        ],
        excluded_implementation_controls: [
            LlmImplementationControl::Temperature,
            LlmImplementationControl::Seed,
            LlmImplementationControl::Sampler,
            LlmImplementationControl::Quantization,
            LlmImplementationControl::PromptTemplate,
            LlmImplementationControl::ChatRoleEncoding,
            LlmImplementationControl::ProviderFunctionJson,
        ],
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: (bounds.maximum_input_bytes() + bounds.maximum_output_bytes()) as u32,
        },
    }
}

fn port_with_temporal(
    name: &str,
    value_kind: &str,
    direction: PortDirection,
    temporal: PortTemporal,
) -> PortDescriptor {
    PortDescriptor {
        port_id: port_id(name),
        value_kind: kind_id(value_kind),
        direction,
        temporal,
        abnormal_kind: None,
    }
}

#[cfg(feature = "plot-catalog")]
pub fn install_llm_semantic_catalog(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    use alloc::string::ToString;
    use conduit_plot::{KindSignature, StartupParameterSignature};

    for contract in llm_semantic_catalog() {
        let kind = contract.kind_id.as_str().to_string();
        let bounds = contract.bounds;
        let mut startup_parameters = vec![
            parameter("maximum-input-bytes", bounds.maximum_input_bytes()),
            parameter("maximum-context-items", bounds.maximum_context_items()),
            parameter("maximum-output-bytes", bounds.maximum_output_bytes()),
            parameter("maximum-work-units", bounds.maximum_work_units()),
            parameter("maximum-history-items", bounds.maximum_history_items()),
        ];
        if kind == LLM_GENERATE_FLOW_KIND {
            startup_parameters.push(parameter(PROVIDER_LOSS_AS_RESULT_PARAMETER, 0));
        }
        startup.insert(KindSignature {
            kind,
            startup_parameters,
        })?;
        profile
            .insert_kind(contract.into_capability_contract())
            .map_err(|error| error.to_string())?;
    }
    fn parameter(name: &str, default: u64) -> StartupParameterSignature {
        StartupParameterSignature {
            name: name.into(),
            value_type: "Count".into(),
            default: Some(default.to_string()),
        }
    }
    Ok(())
}
