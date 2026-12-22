//! Provider-neutral, bounded Body Chat prompt and conversation state.

#[cfg(feature = "plot-catalog")]
use alloc::string::ToString;
use alloc::vec;
use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use conduit_core::CapabilityLimits;
#[cfg(feature = "plot-catalog")]
use conduit_core::{
    kind_id, port_id, Kind, KindIdentity, PortDescriptor, PortDirection, PortTemporal,
};
#[cfg(feature = "plot-catalog")]
use conduit_plot::{KindProjection, KindSignature, ProfileCatalog, StartupCatalog};
use serde::{ser::SerializeStruct, Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    BodyChatHistoryItem, BodyChatMessage, BodyChatRefusal, BodyChatRole, BodyChatRoleForm,
    BodyConversationalSummary,
};

pub const BODY_CHAT_PROMPT_KIND: &str = "body/chat-prompt";
pub const BODY_CHAT_TURN_PROMPT_KIND: &str = "body/chat-turn-prompt";
pub const MAXIMUM_BODY_CHAT_INSTRUCTION_BYTES: usize = 512;
pub(crate) const DEFAULT_BODY_CHAT_INSTRUCTION: &str = "Answer as this body, briefly and only from the supplied current body truth and explicitly labeled conversation history. Never claim an action occurred merely because it was requested.";
pub const BODY_CONVERSATION_CONTEXT_KIND: &str = "body/conversation-context";
pub const BODY_CONVERSATION_CONTEXT_REVISION: &str = "conduit.body/conversation-context@2";
pub const BODY_CHAT_PROMPT_REVISION: &str = "conduit.body/chat-prompt@3";
pub const BODY_CHAT_PLOT_KIND: &str = "body-chat";
pub const BODY_CHAT_PLOT_REVISION: &str = "conduit.body/chat-plot@3";
pub const MAXIMUM_BODY_CHAT_HISTORY_ITEMS: usize = 16;
pub const MAXIMUM_BODY_CHAT_CONTEXT_BYTES: usize = 32_768;
pub const MAXIMUM_BODY_CHAT_PROMPT_BYTES: usize = 4_096;
pub const BODY_CONVERSATIONAL_SUMMARY_SCHEMA: &str = "conduit.body/conversational-summary@1";
pub const MAXIMUM_BODY_CONVERSATIONAL_SUMMARY_BYTES: usize = 1_024;
pub const MAXIMUM_BODY_CONVERSATIONAL_SUMMARY_ITEMS: usize =
    conduit_body::MAXIMUM_CONVERSATION_HOSTS
        + conduit_body::MAXIMUM_CONVERSATION_PLOTS
        + conduit_body::MAXIMUM_CONVERSATION_LINES;

impl BodyConversationalSummary {
    pub fn project(
        context: &conduit_body::BodyConversationContext,
    ) -> Result<Self, BodyChatRefusal> {
        validate_context(context)?;
        let count =
            |value: usize| u16::try_from(value).map_err(|_| BodyChatRefusal::ContextBoundExceeded);
        let execution = if context.active_play_id.is_some() {
            "playing"
        } else if context.current_plan_id.is_some() {
            "planned"
        } else {
            "idle"
        };
        let summary = Self::new(
            count(context.active_plots.len())?,
            context.display_name.clone(),
            execution.into(),
            "awake".into(),
            count(context.hosts.iter().filter(|host| !host.present).count())?,
            count(context.hosts.iter().filter(|host| host.present).count())?,
            count(
                context
                    .lines
                    .iter()
                    .filter(|line| line.availability == Some(conduit_core::LineAvailability::Ready))
                    .count(),
            )?,
            BODY_CONVERSATIONAL_SUMMARY_SCHEMA.into(),
            count(
                context
                    .lines
                    .iter()
                    .filter(|line| {
                        line.availability == Some(conduit_core::LineAvailability::Unavailable)
                    })
                    .count(),
            )?,
            count(
                context
                    .lines
                    .iter()
                    .filter(|line| line.availability.is_none())
                    .count(),
            )?,
        )
        .map_err(|_| BodyChatRefusal::ContextBoundExceeded)?;
        let encoded = serde_json::to_vec(&summary).map_err(|_| BodyChatRefusal::Encoding)?;
        if encoded.len() > MAXIMUM_BODY_CONVERSATIONAL_SUMMARY_BYTES {
            return Err(BodyChatRefusal::ContextBoundExceeded);
        }
        Ok(summary)
    }

    pub fn canonical_bytes(&self) -> Result<Vec<u8>, BodyChatRefusal> {
        if self.schema() != BODY_CONVERSATIONAL_SUMMARY_SCHEMA
            || self.lifecycle() != "awake"
            || !matches!(self.execution().as_str(), "idle" | "planned" | "playing")
            || usize::from(*self.present_hosts()) + usize::from(*self.offline_hosts())
                > conduit_body::MAXIMUM_CONVERSATION_HOSTS
            || usize::from(*self.active_plots()) > conduit_body::MAXIMUM_CONVERSATION_PLOTS
            || usize::from(*self.ready_lines())
                + usize::from(*self.unavailable_lines())
                + usize::from(*self.unknown_lines())
                > conduit_body::MAXIMUM_CONVERSATION_LINES
        {
            return Err(BodyChatRefusal::MalformedContext);
        }
        let encoded = serde_json::to_vec(self).map_err(|_| BodyChatRefusal::Encoding)?;
        if encoded.len() > MAXIMUM_BODY_CONVERSATIONAL_SUMMARY_BYTES {
            return Err(BodyChatRefusal::ContextBoundExceeded);
        }
        Ok(encoded)
    }
}

impl Serialize for BodyConversationalSummary {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut record = serializer.serialize_struct("BodyConversationalSummary", 10)?;
        record.serialize_field("schema", self.schema())?;
        record.serialize_field("display_name", self.display_name())?;
        record.serialize_field("lifecycle", self.lifecycle())?;
        record.serialize_field("present_hosts", self.present_hosts())?;
        record.serialize_field("offline_hosts", self.offline_hosts())?;
        record.serialize_field("active_plots", self.active_plots())?;
        record.serialize_field("execution", self.execution())?;
        record.serialize_field("ready_lines", self.ready_lines())?;
        record.serialize_field("unavailable_lines", self.unavailable_lines())?;
        record.serialize_field("unknown_lines", self.unknown_lines())?;
        record.end()
    }
}

#[derive(Deserialize)]
struct BodyConversationalSummaryWire {
    schema: String,
    display_name: String,
    lifecycle: String,
    present_hosts: u16,
    offline_hosts: u16,
    active_plots: u16,
    execution: String,
    ready_lines: u16,
    unavailable_lines: u16,
    unknown_lines: u16,
}

impl<'de> Deserialize<'de> for BodyConversationalSummary {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = BodyConversationalSummaryWire::deserialize(deserializer)?;
        Self::new(
            wire.active_plots,
            wire.display_name,
            wire.execution,
            wire.lifecycle,
            wire.offline_hosts,
            wire.present_hosts,
            wire.ready_lines,
            wire.schema,
            wire.unavailable_lines,
            wire.unknown_lines,
        )
        .map_err(|_| serde::de::Error::custom("body conversational summary exceeds its bounds"))
    }
}

impl Serialize for BodyChatHistoryItem {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut record = serializer.serialize_struct("BodyChatHistoryItem", 2)?;
        record.serialize_field("role", self.role())?;
        record.serialize_field("text", self.text().get())?;
        record.end()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BodyChatGenerationRequest {
    pub request_identity: String,
    pub context_basis: conduit_body::BodyConversationContextBasis,
    pub model_context_sha256: [u8; 32],
    pub encoded_request: Vec<u8>,
}

pub fn encode_body_conversation_context(
    context: &conduit_body::BodyConversationContext,
) -> Result<Vec<u8>, BodyChatRefusal> {
    let mut encoded = Vec::with_capacity(MAXIMUM_BODY_CHAT_CONTEXT_BYTES);
    encode_body_conversation_context_into(context, &mut encoded)?;
    Ok(encoded)
}

pub fn encode_body_conversation_context_into(
    context: &conduit_body::BodyConversationContext,
    encoded: &mut Vec<u8>,
) -> Result<(), BodyChatRefusal> {
    validate_context(context)?;
    if encoded.capacity() < MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
        return Err(BodyChatRefusal::ContextBoundExceeded);
    }
    let replacement = serde_json::to_vec(context).map_err(|_| BodyChatRefusal::Encoding)?;
    if replacement.len() > MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
        return Err(BodyChatRefusal::ContextBoundExceeded);
    }
    encoded.clear();
    encoded.extend_from_slice(&replacement);
    Ok(())
}

pub fn encode_body_conversation_context_slice(
    context: &conduit_body::BodyConversationContext,
    encoded: &mut [u8],
) -> Result<usize, BodyChatRefusal> {
    validate_context(context)?;
    if encoded.len() < MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
        return Err(BodyChatRefusal::ContextBoundExceeded);
    }
    serde_json_core::to_slice(context, encoded).map_err(|_| BodyChatRefusal::ContextBoundExceeded)
}

pub fn decode_body_conversation_context(
    encoded: &[u8],
) -> Result<conduit_body::BodyConversationContext, BodyChatRefusal> {
    if encoded.len() > MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
        return Err(BodyChatRefusal::ContextBoundExceeded);
    }
    let context = serde_json::from_slice(encoded).map_err(|_| BodyChatRefusal::MalformedContext)?;
    validate_context(&context)?;
    if serde_json::to_vec(&context).map_err(|_| BodyChatRefusal::Encoding)? != encoded {
        return Err(BodyChatRefusal::MalformedContext);
    }
    Ok(context)
}

fn validate_context(
    context: &conduit_body::BodyConversationContext,
) -> Result<(), BodyChatRefusal> {
    if context.schema != "conduit.body/conversation-context-value@2" {
        return Err(BodyChatRefusal::WrongContextSchema);
    }
    if context.basis.body_id != context.body_id
        || context.basis.wake_id != context.wake_id
        || context.basis.wake_sequence != context.wake_sequence
    {
        return Err(BodyChatRefusal::MalformedContext);
    }
    if context.display_name.is_empty()
        || context.display_name.len() > conduit_body::MAXIMUM_BODY_DISPLAY_NAME_BYTES
        || context.hosts.len() > conduit_body::MAXIMUM_CONVERSATION_HOSTS
        || context.active_plots.len() > conduit_body::MAXIMUM_CONVERSATION_PLOTS
        || context.lines.len() > conduit_body::MAXIMUM_CONVERSATION_LINES
        || context.recent_sign_ids.len() > conduit_body::MAXIMUM_CONVERSATION_SIGNS
        || context.lines.iter().any(|line| line.line_id.is_empty())
    {
        return Err(BodyChatRefusal::MalformedContext);
    }
    Ok(())
}

#[derive(Serialize)]
struct Prompt<'a> {
    schema: &'static str,
    request_identity: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_turn_identity: Option<&'a str>,
    body: &'a BodyConversationalSummary,
    history: HistorySuffix<'a>,
    current_message: &'a str,
    // Keep the author's interpretation of the facts next to the current turn.
    instruction: &'a str,
}

struct HistorySuffix<'a> {
    history: &'a VecDeque<BodyChatHistoryItem>,
    skip: usize,
}

impl Serialize for HistorySuffix<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.history.iter().skip(self.skip))
    }
}

#[derive(Clone, Debug)]
pub struct BodyChatPromptState {
    context: conduit_body::BodyConversationContext,
    model_context: BodyConversationalSummary,
    model_context_sha256: [u8; 32],
    history: VecDeque<BodyChatHistoryItem>,
    maximum_history_items: usize,
}

impl BodyChatPromptState {
    pub fn new(
        encoded_context: &[u8],
        maximum_history_items: usize,
    ) -> Result<Self, BodyChatRefusal> {
        if encoded_context.len() > MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
            return Err(BodyChatRefusal::ContextBoundExceeded);
        }
        if maximum_history_items == 0 || maximum_history_items > MAXIMUM_BODY_CHAT_HISTORY_ITEMS {
            return Err(BodyChatRefusal::HistoryBoundExceeded);
        }
        let context = decode_body_conversation_context(encoded_context)?;
        let model_context = BodyConversationalSummary::project(&context)?;
        let model_context_sha256 = Sha256::digest(model_context.canonical_bytes()?).into();
        Ok(Self {
            context,
            model_context,
            model_context_sha256,
            history: VecDeque::with_capacity(maximum_history_items),
            maximum_history_items,
        })
    }

    pub fn replace_context(&mut self, encoded_context: &[u8]) -> Result<(), BodyChatRefusal> {
        let replacement = Self::new(encoded_context, self.maximum_history_items)?;
        self.context = replacement.context;
        self.model_context = replacement.model_context;
        self.model_context_sha256 = replacement.model_context_sha256;
        Ok(())
    }

    pub fn request(
        &mut self,
        message: &[u8],
    ) -> Result<BodyChatGenerationRequest, BodyChatRefusal> {
        self.request_with_turn(message, None, DEFAULT_BODY_CHAT_INSTRUCTION)
    }

    pub fn request_for_turn(
        &mut self,
        message: &[u8],
        identity: &str,
    ) -> Result<BodyChatGenerationRequest, BodyChatRefusal> {
        self.request_for_turn_with_instruction(message, identity, DEFAULT_BODY_CHAT_INSTRUCTION)
    }

    pub fn request_for_turn_with_instruction(
        &mut self,
        message: &[u8],
        identity: &str,
        instruction: &str,
    ) -> Result<BodyChatGenerationRequest, BodyChatRefusal> {
        if instruction.trim().is_empty() || instruction.len() > MAXIMUM_BODY_CHAT_INSTRUCTION_BYTES
        {
            return Err(BodyChatRefusal::PromptBoundExceeded);
        }
        if identity.is_empty() || identity.len() > 256 {
            return Err(BodyChatRefusal::MalformedContext);
        }
        self.request_with_turn(message, Some(identity), instruction)
    }

    fn request_with_turn(
        &mut self,
        message: &[u8],
        source_turn_identity: Option<&str>,
        instruction: &str,
    ) -> Result<BodyChatGenerationRequest, BodyChatRefusal> {
        let message = decode_message(message)?;
        let model_context_sha256 = self.model_context_sha256;
        let mut encoded_request = vec![0; MAXIMUM_BODY_CHAT_PROMPT_BYTES];
        let mut skip = 0;
        let request_identity = loop {
            let mut digest = Sha256::new();
            digest.update(b"conduit-body-chat-request-context-first-v1\0");
            if let Some(identity) = source_turn_identity {
                digest.update(b"admitted-turn\0");
                digest.update((identity.len() as u64).to_le_bytes());
                digest.update(identity.as_bytes());
            }
            if instruction != DEFAULT_BODY_CHAT_INSTRUCTION {
                digest.update(b"authored-instruction\0");
                digest.update((instruction.len() as u64).to_le_bytes());
                digest.update(instruction.as_bytes());
            }
            digest.update(model_context_sha256);
            digest.update(message.get().as_bytes());
            for item in self.history.iter().skip(skip) {
                digest.update(BodyChatRoleForm::encode(*item.role()));
                digest.update(item.text().get().as_bytes());
            }
            let request_identity = format!("body-chat-request/{:x}", digest.finalize());
            let prompt = Prompt {
                schema: "conduit.body/chat-prompt-value@4",
                request_identity: &request_identity,
                source_turn_identity,
                instruction,
                current_message: message.get(),
                history: HistorySuffix {
                    history: &self.history,
                    skip,
                },
                body: &self.model_context,
            };
            match serde_json_core::to_slice(&prompt, &mut encoded_request) {
                Ok(length) => {
                    encoded_request.truncate(length);
                    break request_identity;
                }
                Err(serde_json_core::ser::Error::BufferFull) if skip < self.history.len() => {
                    skip += 1;
                }
                Err(serde_json_core::ser::Error::BufferFull) => {
                    return Err(BodyChatRefusal::PromptBoundExceeded);
                }
                Err(_) => return Err(BodyChatRefusal::Encoding),
            }
        };
        self.push(
            BodyChatHistoryItem::new(BodyChatRole::Human, message)
                .map_err(|_| BodyChatRefusal::MessageBoundExceeded)?,
        );
        Ok(BodyChatGenerationRequest {
            request_identity,
            context_basis: self.context.basis.clone(),
            model_context_sha256,
            encoded_request,
        })
    }

    pub fn record_response(&mut self, response: &[u8]) -> Result<(), BodyChatRefusal> {
        let response = decode_message(response)?;
        self.push(
            BodyChatHistoryItem::new(BodyChatRole::Body, response)
                .map_err(|_| BodyChatRefusal::MessageBoundExceeded)?,
        );
        Ok(())
    }

    pub fn history(&self) -> &VecDeque<BodyChatHistoryItem> {
        &self.history
    }
    fn push(&mut self, item: BodyChatHistoryItem) {
        if self.history.len() == self.maximum_history_items {
            self.history.pop_front();
        }
        self.history.push_back(item);
    }
}

fn decode_message(bytes: &[u8]) -> Result<BodyChatMessage, BodyChatRefusal> {
    if bytes.is_empty() {
        return Err(BodyChatRefusal::EmptyMessage);
    }
    let text = core::str::from_utf8(bytes).map_err(|_| BodyChatRefusal::MalformedContext)?;
    BodyChatMessage::new(text.into()).map_err(|_| BodyChatRefusal::MessageBoundExceeded)
}

#[cfg(feature = "plot-catalog")]
pub fn body_chat_prompt_definition() -> KindProjection {
    KindProjection {
        kind_id: kind_id(BODY_CHAT_PROMPT_KIND),
        kind_contract_revision: KindIdentity::from(BODY_CHAT_PROMPT_REVISION),
        inputs: vec![
            port(
                "message",
                conduit_text::TEXT_VALUE_KIND,
                PortTemporal::Flow { closes: true },
            ),
            port(
                "response",
                conduit_text::TEXT_VALUE_KIND,
                PortTemporal::Flow { closes: true },
            ),
            port(
                "context",
                conduit_body::BODY_CONVERSATION_CONTEXT_VALUE_KIND,
                PortTemporal::Current,
            ),
        ],
        outputs: vec![
            output("request", conduit_ai::GENERATION_REQUEST_VALUE_KIND),
            output("human-message", conduit_text::TEXT_VALUE_KIND),
            output("body-message", conduit_text::TEXT_VALUE_KIND),
        ],
        configuration: vec![],
    }
}

#[cfg(feature = "plot-catalog")]
pub fn body_conversation_context_definition() -> KindProjection {
    KindProjection {
        kind_id: kind_id(BODY_CONVERSATION_CONTEXT_KIND),
        kind_contract_revision: KindIdentity::from(BODY_CONVERSATION_CONTEXT_REVISION),
        inputs: vec![],
        outputs: vec![PortDescriptor {
            port_id: port_id("context"),
            value_kind: kind_id(conduit_body::BODY_CONVERSATION_CONTEXT_VALUE_KIND),
            direction: PortDirection::Output,
            temporal: PortTemporal::Current,
            abnormal_kind: None,
        }],
        configuration: vec![],
    }
}

#[cfg(feature = "plot-catalog")]
fn port(name: &str, kind: &str, temporal: PortTemporal) -> PortDescriptor {
    PortDescriptor {
        port_id: port_id(name),
        value_kind: kind_id(kind),
        direction: PortDirection::Input,
        temporal,
        abnormal_kind: None,
    }
}
#[cfg(feature = "plot-catalog")]
fn output(name: &str, kind: &str) -> PortDescriptor {
    PortDescriptor {
        port_id: port_id(name),
        value_kind: kind_id(kind),
        direction: PortDirection::Output,
        temporal: PortTemporal::Flow { closes: true },
        abnormal_kind: None,
    }
}

#[cfg(feature = "plot-catalog")]
pub fn install_body_chat_catalog(
    startup: &mut StartupCatalog,
    profile: &mut ProfileCatalog,
) -> Result<(), String> {
    startup.insert_value_kind_alias(
        "BodyConversationContext",
        kind_id(conduit_body::BODY_CONVERSATION_CONTEXT_VALUE_KIND),
    )?;
    startup.insert(KindSignature {
        kind: BODY_CHAT_PROMPT_KIND.into(),
        startup_parameters: vec![],
    })?;
    profile
        .insert_kind(body_chat_prompt_semantic_contract())
        .map_err(|error| error.to_string())?;
    startup.insert(KindSignature {
        kind: BODY_CONVERSATION_CONTEXT_KIND.into(),
        startup_parameters: vec![],
    })?;
    profile
        .insert_kind(body_conversation_context_semantic_contract())
        .map_err(|error| error.to_string())?;
    startup.insert(KindSignature {
        kind: BODY_CHAT_PLOT_KIND.into(),
        startup_parameters: vec![],
    })?;
    profile
        .insert(KindProjection {
            kind_id: kind_id(BODY_CHAT_PLOT_KIND),
            kind_contract_revision: KindIdentity::from(BODY_CHAT_PLOT_REVISION),
            inputs: vec![],
            outputs: vec![],
            configuration: vec![],
        })
        .map_err(|error| error.to_string())
}

pub fn body_chat_prompt_limits() -> CapabilityLimits {
    CapabilityLimits {
        max_active_instances: 1,
        max_queue_items: MAXIMUM_BODY_CHAT_HISTORY_ITEMS as u16,
        // The shared queue ceiling must admit the larger context input.
        max_queue_bytes: MAXIMUM_BODY_CHAT_CONTEXT_BYTES.max(MAXIMUM_BODY_CHAT_PROMPT_BYTES) as u32,
    }
}

#[cfg(feature = "plot-catalog")]
pub fn body_chat_prompt_semantic_contract() -> Kind {
    semantic_contract(body_chat_prompt_definition(), body_chat_prompt_limits())
}

#[cfg(feature = "plot-catalog")]
pub fn body_chat_turn_prompt_semantic_contract(turn_kind: &str) -> Kind {
    let mut definition = body_chat_prompt_definition();
    definition.kind_id = kind_id(BODY_CHAT_TURN_PROMPT_KIND);
    definition.kind_contract_revision = KindIdentity::from("conduit.body/chat-turn-prompt@4");
    definition.inputs[0].value_kind = kind_id(turn_kind);
    definition.inputs[1].temporal = PortTemporal::Flow { closes: false };
    definition.outputs[1].value_kind = kind_id(turn_kind);
    // Committed reply rows already flow to the Face from the segmenter.
    // History feedback is a state update, with no duplicate publication.
    definition
        .outputs
        .retain(|port| port.port_id.as_str() != "body-message");
    let mut contract = semantic_contract(definition, body_chat_prompt_limits());
    let answer = conduit_core::CheckedValueContract::new(
        kind_id(conduit_text::TEXT_VALUE_KIND),
        BodyChatMessage::MAXIMUM_BYTES as u32,
        vec![],
    )
    .expect("finite Body response");
    contract
        .semantic_laws
        .push(conduit_core::KindSemanticLaw::ValueContracts(vec![
            crate::committed_reply_catalog::context_input_bound(),
            conduit_core::FrontValueContract {
                location: conduit_core::FrontValueLocation::Input(port_id("response")),
                contract: answer,
            },
            conduit_core::FrontValueContract {
                location: conduit_core::FrontValueLocation::Output(port_id("request")),
                contract: conduit_core::CheckedValueContract::new(
                    kind_id(conduit_ai::GENERATION_REQUEST_VALUE_KIND),
                    MAXIMUM_BODY_CHAT_PROMPT_BYTES as u32,
                    vec![],
                )
                .expect("finite Body prompt"),
            },
        ]));
    contract
        .startup_parameters
        .push(conduit_core::FrontStartupParameter {
            name: "instruction".into(),
            value_type: kind_id("value/text"),
            has_default: true,
        });
    contract
        .configuration
        .push(conduit_core::KindConfigurationField {
            key: "instruction".into(),
            default_value: conduit_core::ConfigurationValue::Text(
                DEFAULT_BODY_CHAT_INSTRUCTION.into(),
            ),
            rule: conduit_core::KindConfigurationRule::TextBytes {
                maximum: MAXIMUM_BODY_CHAT_INSTRUCTION_BYTES as u32,
            },
        });
    contract
}

#[cfg(feature = "plot-catalog")]
pub fn body_conversation_context_semantic_contract() -> Kind {
    semantic_contract(
        body_conversation_context_definition(),
        CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: MAXIMUM_BODY_CHAT_CONTEXT_BYTES as u32,
        },
    )
}

#[cfg(feature = "plot-catalog")]
fn semantic_contract(definition: KindProjection, limits: CapabilityLimits) -> Kind {
    Kind {
        startup_parameters: vec![],
        shorthand: None,
        kind_id: definition.kind_id,
        kind_contract_revision: definition.kind_contract_revision,
        inputs: definition.inputs,
        outputs: definition.outputs,
        configuration: Default::default(),
        semantic_laws: Default::default(),
        limits,
    }
}
