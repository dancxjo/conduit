//! Portable chat-state/submit contracts and browser realization offers.

#[cfg(feature = "plot-catalog")]
use alloc::string::{String, ToString};
use alloc::{vec, vec::Vec};
use conduit_core::{
    kind_id, port_id, ArtifactId, Back, BackOfferBuilder, CapabilityId, CapabilityLimits,
    CapabilityOffer, ExecutionProfileId, FrontStartupParameter, HostCallContractId,
    HostCallRequirement, ImplementationId, Kind, KindIdentity, PortDescriptor, PortDirection,
    PortTemporal, ResourceOffer,
};
use conduit_face::{FACE_VALUE_KIND, MAX_FACE_INTERACTION_BYTES, MAX_FACE_TOTAL_BYTES};

use crate::{CHAT_SEND_ACTION, MAXIMUM_CHAT_HISTORY_ITEMS, MAXIMUM_CHAT_MESSAGE_BYTES};

#[cfg(feature = "plot-catalog")]
mod authored;
#[cfg(feature = "plot-catalog")]
use authored::chat_authored_state_contract;
#[cfg(feature = "plot-catalog")]
pub use authored::chat_authored_state_offer;

pub const CHAT_AUTHORED_STATE_KIND: &str = "chat/authored-state";
pub const CHAT_AUTHORED_STATE_REVISION: &str = "conduit.chat/authored-state@2";
pub const CHAT_STATE_HUMAN_HOST_CALL: &str = "conduit.chat/state-human@1";
pub const CHAT_STATE_REPLY_HOST_CALL: &str = "conduit.chat/state-reply@1";
pub const CHAT_STATE_BODY_HOST_CALL: &str = "conduit.chat/state-body@1";
pub const CHAT_STATE_KIND: &str = "chat/state";
pub const CHAT_SUBMIT_KIND: &str = "chat/submit";
pub const CHAT_STATE_REVISION: &str = "conduit.chat/state@1";
pub const CHAT_SUBMIT_REVISION: &str = "conduit.chat/submit@1";
pub const CHAT_STATE_MESSAGE_HOST_CALL: &str = "conduit.chat/state-message@1";
pub const CHAT_STATE_CONNECTION_HOST_CALL: &str = "conduit.chat/state-connection@1";
pub const CHAT_SUBMIT_HOST_CALL: &str = "conduit.chat/submit@1";
pub const CHAT_FROM_WEBSOCKET_KIND: &str = "chat/from-websocket";
pub const CHAT_TO_WEBSOCKET_KIND: &str = "chat/to-websocket";
pub const CHAT_CONNECTION_FROM_WEBSOCKET_KIND: &str = "chat/connection-from-websocket";
pub const CHAT_CURRENT_CONNECTION_KIND: &str = "chat/current-connection";
pub const CHAT_FROM_WEBSOCKET_HOST_CALL: &str = "conduit.chat/from-websocket@1";
pub const CHAT_TO_WEBSOCKET_HOST_CALL: &str = "conduit.chat/to-websocket@1";
pub const CHAT_CONNECTION_FROM_WEBSOCKET_HOST_CALL: &str =
    "conduit.chat/connection-from-websocket@1";
pub const CHAT_CURRENT_CONNECTION_HOST_CALL: &str = "conduit.chat/current-connection@1";
pub const CHAT_CONFIGURATION_FIELDS: [(&str, &str); 7] = [
    ("title", "Text"),
    ("history-label", "Text"),
    ("input-label", "Text"),
    ("submit-label", "Text"),
    ("status-label", "Text"),
    ("maximum-history-items", "Count"),
    ("maximum-message-bytes", "Count"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserChatFamily {
    pub resources: Vec<ResourceOffer>,
    pub capabilities: Vec<CapabilityOffer>,
}

pub fn browser_chat_family() -> BrowserChatFamily {
    BrowserChatFamily {
        resources: Vec::new(),
        capabilities: vec![
            chat_state_offer(),
            chat_submit_offer(),
            chat_transport_adapter_offer(
                CHAT_FROM_WEBSOCKET_KIND,
                CHAT_FROM_WEBSOCKET_HOST_CALL,
                conduit_net::WEBSOCKET_MESSAGE_VALUE_KIND,
                conduit_text::TEXT_VALUE_KIND,
                PortTemporal::Flow { closes: true },
                PortTemporal::Flow { closes: true },
            ),
            chat_transport_adapter_offer(
                CHAT_CONNECTION_FROM_WEBSOCKET_KIND,
                CHAT_CONNECTION_FROM_WEBSOCKET_HOST_CALL,
                conduit_net::BOOLEAN_VALUE_KIND,
                conduit_core::BOOL_INFO_ID,
                PortTemporal::Current,
                PortTemporal::Current,
            ),
            chat_transport_adapter_offer(
                CHAT_CURRENT_CONNECTION_KIND,
                CHAT_CURRENT_CONNECTION_HOST_CALL,
                conduit_core::BOOL_INFO_ID,
                conduit_core::BOOL_INFO_ID,
                PortTemporal::Value,
                PortTemporal::Current,
            ),
            chat_transport_adapter_offer(
                CHAT_TO_WEBSOCKET_KIND,
                CHAT_TO_WEBSOCKET_HOST_CALL,
                conduit_text::TEXT_VALUE_KIND,
                conduit_net::WEBSOCKET_MESSAGE_VALUE_KIND,
                PortTemporal::Flow { closes: true },
                PortTemporal::Flow { closes: true },
            ),
        ],
    }
}

fn chat_transport_adapter_offer(
    kind: &str,
    operation: &str,
    input: &str,
    output: &str,
    input_temporal: PortTemporal,
    output_temporal: PortTemporal,
) -> CapabilityOffer {
    BackOfferBuilder::new(
        chat_transport_adapter_contract(kind, input, output, input_temporal, output_temporal),
        Back {
            capability_id: CapabilityId::from(kind),
            execution_profile_id: ExecutionProfileId::from("conduit.chat/transport-text-adapter@1"),
            implementation_id: ImplementationId::from("chat/transport-text-adapter@1"),
            artifact_id: ArtifactId::from("conduit-browser-runtime/chat-transport-text-adapter@1"),
            host_calls: vec![host_call(
                operation,
                MAXIMUM_CHAT_MESSAGE_BYTES,
                MAXIMUM_CHAT_MESSAGE_BYTES,
            )],
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

fn chat_transport_adapter_contract(
    kind: &str,
    input: &str,
    output: &str,
    input_temporal: PortTemporal,
    output_temporal: PortTemporal,
) -> Kind {
    Kind {
        startup_parameters: Vec::new(),
        shorthand: None,
        kind_id: kind_id(kind),
        kind_contract_revision: KindIdentity::from("conduit.chat/transport-text-adapter@1"),
        inputs: vec![port("source", input, PortDirection::Input, input_temporal)],
        outputs: vec![port(
            "value",
            output,
            PortDirection::Output,
            output_temporal,
        )],
        configuration: Default::default(),
        semantic_laws: Default::default(),
        limits: limits(64, MAXIMUM_CHAT_MESSAGE_BYTES * 64),
    }
}

pub fn chat_state_offer() -> CapabilityOffer {
    chat_state_realization(
        chat_state_contract(),
        vec![chat_message_host_call(CHAT_STATE_MESSAGE_HOST_CALL)],
    )
}

fn chat_message_host_call(contract: &str) -> HostCallRequirement {
    host_call(
        contract,
        MAXIMUM_CHAT_MESSAGE_BYTES,
        MAX_FACE_TOTAL_BYTES as u32,
    )
}

fn chat_state_realization(
    contract: Kind,
    message_calls: Vec<HostCallRequirement>,
) -> CapabilityOffer {
    let mut host_calls: Vec<_> = core::iter::once(host_call(
        CHAT_STATE_CONNECTION_HOST_CALL,
        1,
        MAX_FACE_TOTAL_BYTES as u32,
    ))
    .chain(message_calls)
    .collect();
    host_calls.sort_unstable_by(|a, b| a.contract_id.cmp(&b.contract_id));
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: CapabilityId::from("browser/chat-state"),
            execution_profile_id: ExecutionProfileId::from("conduit.chat/state-kernel@1"),
            implementation_id: ImplementationId::from("chat/portable-state@1"),
            artifact_id: ArtifactId::from("conduit-browser-runtime/chat-state@1"),
            host_calls,
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

fn chat_state_contract() -> Kind {
    Kind {
        startup_parameters: CHAT_CONFIGURATION_FIELDS
            .iter()
            .map(|(name, value_type)| FrontStartupParameter {
                name: (*name).into(),
                value_type: kind_id(match *value_type {
                    "Text" => "value/text",
                    "Count" => "value/count",
                    exact => exact,
                }),
                has_default: true,
            })
            .collect(),
        shorthand: None,
        kind_id: kind_id(CHAT_STATE_KIND),
        kind_contract_revision: KindIdentity::from(CHAT_STATE_REVISION),
        inputs: chat_state_inputs(),
        outputs: vec![port(
            "face",
            FACE_VALUE_KIND,
            PortDirection::Output,
            PortTemporal::Flow { closes: true },
        )],
        configuration: CHAT_CONFIGURATION_FIELDS
            .iter()
            .map(|(name, value_type)| configuration(name, value_type))
            .collect(),
        semantic_laws: Default::default(),
        limits: limits(
            MAXIMUM_CHAT_HISTORY_ITEMS as u16,
            MAX_FACE_TOTAL_BYTES as u32 * 2,
        ),
    }
}

pub fn chat_submit_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        chat_submit_contract(),
        Back {
            capability_id: CapabilityId::from("browser/chat-submit"),
            execution_profile_id: ExecutionProfileId::from("conduit.chat/submit-kernel@1"),
            implementation_id: ImplementationId::from("chat/typed-submit@1"),
            artifact_id: ArtifactId::from("conduit-browser-runtime/chat-submit@1"),
            host_calls: vec![host_call(
                CHAT_SUBMIT_HOST_CALL,
                MAX_FACE_INTERACTION_BYTES as u32,
                MAXIMUM_CHAT_MESSAGE_BYTES,
            )],
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

fn chat_submit_contract() -> Kind {
    Kind {
        startup_parameters: vec![
            FrontStartupParameter {
                name: "action".into(),
                value_type: conduit_core::kind_id("value/text"),
                has_default: true,
            },
            FrontStartupParameter {
                name: "maximum-message-bytes".into(),
                value_type: conduit_core::kind_id("value/count"),
                has_default: true,
            },
        ],
        shorthand: None,
        kind_id: kind_id(CHAT_SUBMIT_KIND),
        kind_contract_revision: KindIdentity::from(CHAT_SUBMIT_REVISION),
        inputs: vec![port(
            "interaction",
            conduit_face::FACE_INTERACTION_VALUE_KIND,
            PortDirection::Input,
            PortTemporal::Flow { closes: true },
        )],
        outputs: vec![port(
            "message",
            conduit_text::TEXT_VALUE_KIND,
            PortDirection::Output,
            PortTemporal::Flow { closes: true },
        )],
        configuration: vec![
            configuration("action", "Text"),
            configuration("maximum-message-bytes", "Count"),
        ],
        semantic_laws: Default::default(),
        limits: limits(8, MAX_FACE_INTERACTION_BYTES as u32 * 8),
    }
}

fn chat_state_inputs() -> Vec<PortDescriptor> {
    vec![
        port(
            "message",
            conduit_text::TEXT_VALUE_KIND,
            PortDirection::Input,
            PortTemporal::Flow { closes: true },
        ),
        port(
            "live",
            conduit_core::BOOL_INFO_ID,
            PortDirection::Input,
            PortTemporal::Current,
        ),
    ]
}

fn port(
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

fn host_call(contract: &str, input: u32, output: u32) -> HostCallRequirement {
    HostCallRequirement {
        contract_id: HostCallContractId::from(contract),
        target_kind: None,
        maximum_in_flight: 1,
        maximum_input_bytes: input,
        maximum_output_bytes: output,
    }
}

fn limits(items: u16, bytes: u32) -> CapabilityLimits {
    CapabilityLimits {
        max_active_instances: 1,
        max_queue_items: items,
        max_queue_bytes: bytes,
    }
}

#[cfg(feature = "plot-catalog")]
pub fn install_browser_chat_catalogs(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    use conduit_plot::{KindSignature, StartupParameterSignature};

    conduit_face::install_mask_plot_value_aliases(startup)?;
    startup.insert_value_kind_alias(
        "CommittedReplySpeech",
        kind_id(crate::CHAT_REPLY_EVENT_VALUE_KIND),
    )?;
    for kind in [chat_state_contract(), chat_authored_state_contract()] {
        let name = kind.kind_id.as_str().to_string();
        startup.insert(KindSignature {
            kind: name.clone(),
            startup_parameters: CHAT_CONFIGURATION_FIELDS
                .iter()
                .map(|(name, value_type)| StartupParameterSignature {
                    name: (*name).into(),
                    value_type: (*value_type).into(),
                    default: Some(default_source(name)),
                })
                .collect(),
        })?;
        profile
            .insert_kind(kind)
            .map_err(|error| alloc::format!("install {name}: {error}"))?;
    }

    startup.insert(KindSignature {
        kind: CHAT_SUBMIT_KIND.into(),
        startup_parameters: vec![
            StartupParameterSignature {
                name: "action".into(),
                value_type: "Text".into(),
                default: Some(format_text(CHAT_SEND_ACTION)),
            },
            StartupParameterSignature {
                name: "maximum-message-bytes".into(),
                value_type: "Count".into(),
                default: Some(MAXIMUM_CHAT_MESSAGE_BYTES.to_string()),
            },
        ],
    })?;
    profile
        .insert_kind(chat_submit_contract())
        .map_err(|error| alloc::format!("install {CHAT_SUBMIT_KIND}: {error}"))?;
    for (kind, input, output, input_temporal, output_temporal) in [
        (
            CHAT_FROM_WEBSOCKET_KIND,
            conduit_net::WEBSOCKET_MESSAGE_VALUE_KIND,
            conduit_text::TEXT_VALUE_KIND,
            PortTemporal::Flow { closes: true },
            PortTemporal::Flow { closes: true },
        ),
        (
            CHAT_TO_WEBSOCKET_KIND,
            conduit_text::TEXT_VALUE_KIND,
            conduit_net::WEBSOCKET_MESSAGE_VALUE_KIND,
            PortTemporal::Flow { closes: true },
            PortTemporal::Flow { closes: true },
        ),
        (
            CHAT_CONNECTION_FROM_WEBSOCKET_KIND,
            conduit_net::BOOLEAN_VALUE_KIND,
            conduit_core::BOOL_INFO_ID,
            PortTemporal::Current,
            PortTemporal::Current,
        ),
        (
            CHAT_CURRENT_CONNECTION_KIND,
            conduit_core::BOOL_INFO_ID,
            conduit_core::BOOL_INFO_ID,
            PortTemporal::Value,
            PortTemporal::Current,
        ),
    ] {
        startup.insert(KindSignature {
            kind: kind.into(),
            startup_parameters: Vec::new(),
        })?;
        let contract =
            chat_transport_adapter_contract(kind, input, output, input_temporal, output_temporal);
        profile
            .insert_kind(contract)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn configuration(name: &str, value_type: &str) -> conduit_core::KindConfigurationField {
    use conduit_core::ConfigurationValue;
    use conduit_core::{KindConfigurationField, KindConfigurationRule};
    if value_type == "Count" {
        let maximum = if name == "maximum-history-items" {
            MAXIMUM_CHAT_HISTORY_ITEMS as u64
        } else {
            MAXIMUM_CHAT_MESSAGE_BYTES as u64
        };
        KindConfigurationField {
            key: name.into(),
            default_value: ConfigurationValue::U64(maximum),
            rule: KindConfigurationRule::U64Range {
                minimum: 1,
                maximum,
            },
        }
    } else {
        let value = default_text(name);
        KindConfigurationField {
            key: name.into(),
            default_value: ConfigurationValue::Text(value.into()),
            rule: KindConfigurationRule::TextBytes { maximum: 256 },
        }
    }
}

#[cfg(feature = "plot-catalog")]
fn default_source(name: &str) -> String {
    if matches!(name, "maximum-history-items" | "maximum-message-bytes") {
        if name == "maximum-history-items" {
            MAXIMUM_CHAT_HISTORY_ITEMS.to_string()
        } else {
            MAXIMUM_CHAT_MESSAGE_BYTES.to_string()
        }
    } else {
        format_text(default_text(name))
    }
}

fn default_text(name: &str) -> &'static str {
    match name {
        "title" => "Conduit Webchat",
        "history-label" => "Chat history",
        "input-label" => "Message",
        "submit-label" => "Send",
        "status-label" => "Connection",
        "action" => CHAT_SEND_ACTION,
        _ => "Chat",
    }
}

#[cfg(feature = "plot-catalog")]
fn format_text(value: &str) -> String {
    alloc::format!("\"{value}\"")
}
