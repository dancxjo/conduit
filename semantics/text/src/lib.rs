#![no_std]

//! Host-neutral, bounded UTF-8 text Kind semantics.
//!
//! This crate owns text Kind identity, exact typed fronts, semantic
//! configuration, finite bounds, and canonical Plot catalog installation. It
//! owns no Host implementation, execution profile, Host Call, artifact,
//! resource, authority, or manifestation claim.

extern crate alloc;

#[allow(dead_code)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/semantic_types.rs"));
}

pub use generated::{
    AddressConfigurationError, AddressDetection, AddressDetectionAddressed,
    AddressDetectionRefusal, AddressName, AddressNames, AddressSet, AddressValueError, MorseError,
    MorseKeyPhase, MorseKeyRefusal, MorseKeyRefusalInvalidPattern, MorseKeyTransition,
    MorsePattern, MorseSegment, MorseSegments,
};

#[allow(dead_code)]
mod generated_patterns {
    include!(concat!(env!("OUT_DIR"), "/pattern_types.rs"));
}
pub use generated_patterns::PortablePatternSpecification;
mod pattern_constructor;
mod pattern_notation;
pub use pattern_constructor::{
    install_pattern_notation, PatternConstructorRefusal, PortablePatternConstructor,
    PATTERN_CONSTRUCTOR_KIND, PATTERN_CONSTRUCTOR_REVISION,
};
pub use pattern_notation::NOTATION_EXPORT_PATH as PATTERN_NOTATION_EXPORT_PATH;
mod portable_pattern;
pub use portable_pattern::{install_portable_pattern_type, PortablePatternSpecificationRefusal};

mod addressed_utterance;
mod morse;
#[cfg(feature = "plot-catalog")]
mod morse_backs;
mod morse_catalog;
mod morse_key;
mod morse_table;
mod morse_values;
mod morse_values_into;
pub use addressed_utterance::*;
pub use morse::*;
#[cfg(feature = "plot-catalog")]
pub use morse_backs::*;
pub use morse_catalog::*;
pub use morse_key::*;
pub use morse_values::*;
pub use morse_values_into::*;

use alloc::{string::String, vec, vec::Vec};
use conduit_core::{
    kind_id, port_id, CapabilityLimits, ConfigurationValue, FrontStartupParameter, Kind,
    KindConfigurationField, KindConfigurationRule, KindIdentity, KindSemanticLaw,
    KindTerminalBehavior, PortDescriptor, PortDirection, PortTemporal,
};

pub const TEXT_VALUE_KIND: &str = "value/text";
pub const MAX_TEXT_BYTES: u32 = 256;

pub const TEXT_LITERAL_KIND: &str = "text/literal";
pub const TEXT_LITERAL_CONTRACT_REVISION: &str = "conduit.std/text-literal@1";
pub const TEXT_LITERAL_FLOW_KIND: &str = "text/literal-flow";
pub const TEXT_LITERAL_FLOW_CONTRACT_REVISION: &str = "conduit.text/literal-flow@1";
pub const TEXT_UPPER_KIND: &str = "text/upper";
pub const TEXT_UPPER_CONTRACT_REVISION: &str = "conduit.std/text-upper@1";
pub const TEXT_JOIN_KIND: &str = "text/join";
pub const TEXT_JOIN_CONTRACT_REVISION: &str = "conduit.std/text-join@1";
pub const ADDRESS_DETECT_KIND: &str = "text/address-detect";
pub const ADDRESS_DETECT_CONTRACT_REVISION: &str = "conduit.text/address-detect@1";
pub const ADDRESS_SET_VALUE_KIND: &str = "text/address-set@1";
pub const ADDRESS_DETECTION_VALUE_KIND: &str = "text/address-detection@1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextConfigurationField {
    pub key: &'static str,
    pub default_value: ConfigurationValue,
    pub maximum_text_bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextKindContract {
    pub kind_id: conduit_core::KindId,
    pub kind_contract_revision: KindIdentity,
    pub inputs: Vec<PortDescriptor>,
    pub outputs: Vec<PortDescriptor>,
    pub configuration: Vec<TextConfigurationField>,
    pub limits: CapabilityLimits,
}

impl TextKindContract {
    pub fn into_semantic_contract(self) -> Kind {
        let terminal_behavior = match self.kind_id.as_str() {
            TEXT_LITERAL_KIND | TEXT_LITERAL_FLOW_KIND => KindTerminalBehavior::EmitsOnce,
            TEXT_UPPER_KIND | TEXT_JOIN_KIND | ADDRESS_DETECT_KIND => {
                KindTerminalBehavior::MirrorsInputTerminal
            }
            _ => unreachable!("text contract kind is closed"),
        };
        let shorthand = match self.kind_id.as_str() {
            TEXT_UPPER_KIND | TEXT_JOIN_KIND => Some((
                self.inputs[0].port_id.clone(),
                self.outputs[0].port_id.clone(),
            )),
            _ => None,
        };
        let startup_parameters = self
            .configuration
            .iter()
            .map(|field| FrontStartupParameter {
                name: field.key.into(),
                value_type: kind_id(TEXT_VALUE_KIND),
                has_default: false,
            })
            .collect();
        let configuration = self
            .configuration
            .into_iter()
            .map(|field| KindConfigurationField {
                key: field.key.into(),
                default_value: field.default_value,
                rule: KindConfigurationRule::TextBytes {
                    maximum: field.maximum_text_bytes,
                },
            })
            .collect();
        Kind {
            startup_parameters,
            shorthand,
            kind_id: self.kind_id,
            kind_contract_revision: self.kind_contract_revision,
            inputs: self.inputs,
            outputs: self.outputs,
            configuration,
            semantic_laws: vec![KindSemanticLaw::Terminal(terminal_behavior)],
            limits: self.limits,
        }
    }
}

pub fn text_literal_semantics() -> TextKindContract {
    TextKindContract {
        kind_id: kind_id(TEXT_LITERAL_KIND),
        kind_contract_revision: KindIdentity::from(TEXT_LITERAL_CONTRACT_REVISION),
        inputs: Vec::new(),
        outputs: vec![text_port(PortDirection::Output)],
        configuration: vec![TextConfigurationField {
            key: "value",
            default_value: ConfigurationValue::Text(String::new()),
            maximum_text_bytes: MAX_TEXT_BYTES,
        }],
        limits: text_limits(),
    }
}

pub fn text_literal_flow_semantics() -> TextKindContract {
    let mut contract = text_literal_semantics();
    contract.kind_id = kind_id(TEXT_LITERAL_FLOW_KIND);
    contract.kind_contract_revision = KindIdentity::from(TEXT_LITERAL_FLOW_CONTRACT_REVISION);
    contract.outputs[0].temporal = PortTemporal::Flow { closes: true };
    contract
}

pub fn text_upper_semantics() -> TextKindContract {
    TextKindContract {
        kind_id: kind_id(TEXT_UPPER_KIND),
        kind_contract_revision: KindIdentity::from(TEXT_UPPER_CONTRACT_REVISION),
        inputs: vec![named_text_port(
            "source",
            TEXT_VALUE_KIND,
            PortDirection::Input,
        )],
        outputs: vec![text_port(PortDirection::Output)],
        configuration: Default::default(),
        limits: text_limits(),
    }
}

pub fn text_join_semantics() -> TextKindContract {
    TextKindContract {
        kind_id: kind_id(TEXT_JOIN_KIND),
        kind_contract_revision: KindIdentity::from(TEXT_JOIN_CONTRACT_REVISION),
        inputs: vec![named_text_port(
            "source",
            TEXT_VALUE_KIND,
            PortDirection::Input,
        )],
        outputs: vec![text_port(PortDirection::Output)],
        configuration: vec![TextConfigurationField {
            key: "prefix",
            default_value: ConfigurationValue::Text(String::new()),
            maximum_text_bytes: MAX_TEXT_BYTES,
        }],
        limits: text_limits(),
    }
}

pub fn address_detect_semantics() -> TextKindContract {
    TextKindContract {
        kind_id: kind_id(ADDRESS_DETECT_KIND),
        kind_contract_revision: KindIdentity::from(ADDRESS_DETECT_CONTRACT_REVISION),
        inputs: vec![
            named_text_port("recognized", TEXT_VALUE_KIND, PortDirection::Input),
            named_text_port("addresses", ADDRESS_SET_VALUE_KIND, PortDirection::Input),
        ],
        outputs: vec![named_text_port(
            "detection",
            ADDRESS_DETECTION_VALUE_KIND,
            PortDirection::Output,
        )],
        configuration: Default::default(),
        limits: CapabilityLimits {
            max_active_instances: 16,
            max_queue_items: 2,
            max_queue_bytes: 4_096,
        },
    }
}

#[cfg(feature = "plot-catalog")]
pub fn install_text_catalogs(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    use alloc::string::ToString;
    use conduit_plot::{KindSignature, StartupParameterSignature};

    install_pattern_notation(startup, profile)?;

    startup.insert_value_kind_alias("AddressSet", kind_id(ADDRESS_SET_VALUE_KIND))?;
    startup.insert_value_kind_alias("AddressDetection", kind_id(ADDRESS_DETECTION_VALUE_KIND))?;

    for (kind, parameter) in [
        (TEXT_LITERAL_KIND, Some(("value", "Text"))),
        (TEXT_LITERAL_FLOW_KIND, Some(("value", "Text"))),
        (TEXT_UPPER_KIND, None),
        (TEXT_JOIN_KIND, Some(("prefix", "Text"))),
        (ADDRESS_DETECT_KIND, None),
    ] {
        startup.insert(KindSignature {
            kind: kind.to_string(),
            startup_parameters: parameter
                .into_iter()
                .map(|(name, value_type)| StartupParameterSignature {
                    name: name.to_string(),
                    value_type: value_type.to_string(),
                    default: None,
                })
                .collect(),
        })?;
    }
    for contract in [
        text_literal_semantics(),
        text_literal_flow_semantics(),
        text_upper_semantics(),
        text_join_semantics(),
        address_detect_semantics(),
    ] {
        profile
            .insert_kind(contract.into_semantic_contract())
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn text_port(direction: PortDirection) -> PortDescriptor {
    named_text_port("text", TEXT_VALUE_KIND, direction)
}

fn named_text_port(name: &str, value_kind: &str, direction: PortDirection) -> PortDescriptor {
    PortDescriptor {
        port_id: port_id(name),
        value_kind: kind_id(value_kind),
        direction,
        temporal: PortTemporal::Value,
        abnormal_kind: None,
    }
}

fn text_limits() -> CapabilityLimits {
    CapabilityLimits {
        max_active_instances: 16,
        max_queue_items: 4,
        max_queue_bytes: MAX_TEXT_BYTES,
    }
}
