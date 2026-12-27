//! Explicit bounded temporal lift: one Value becomes one closing Flow item.
use alloc::{vec, vec::Vec};
use conduit_core::*;
pub const FLOW_SINGLETON_KIND: &str = "flow/singleton";
pub const FLOW_SINGLETON_REVISION: &str = "conduit.flow/singleton@1";
pub fn flow_singleton_semantic_contract(
    value: &CheckedValueContract,
    schema: &StructuredInfoType,
) -> Result<Kind, &'static str> {
    // A nominal leaf can travel as either the existing raw Value Kind, or
    // as an explicitly typed canonical StructuredInfo envelope. The latter
    // has its own exact profile KindId; it is not the raw leaf identifier.
    if matches!(schema.shape(), StructuredInfoTypeShape::Leaf(kind) if kind != &value.value_kind) {
        value
            .validate_definition()
            .map_err(|_| "invalid singleton value contract")?;
        if schema
            .profile()
            .map_err(|_| "invalid singleton schema")?
            .value_kind()
            != &value.value_kind
            || !value.constraints.is_empty()
        {
            return Err("singleton envelope differs from its exact value contract");
        }
        PreparedStructuredValueValidator::new(schema, value.maximum_bytes as usize)
            .map_err(|_| "singleton envelope exceeds its admitted extent")?;
    } else {
        super::seeded_state_semantic_contract(value, schema)?;
    }
    let port = |name: &str, direction, temporal| PortDescriptor {
        port_id: port_id(name),
        value_kind: value.value_kind.clone(),
        direction,
        temporal,
        abnormal_kind: None,
    };
    Ok(Kind {
        kind_id: kind_id(FLOW_SINGLETON_KIND),
        kind_contract_revision: FLOW_SINGLETON_REVISION.into(),
        startup_parameters: Vec::new(),
        shorthand: Some((port_id("value"), port_id("flow"))),
        inputs: vec![port("value", PortDirection::Input, PortTemporal::Value)],
        outputs: vec![port(
            "flow",
            PortDirection::Output,
            PortTemporal::Flow { closes: true },
        )],
        configuration: Vec::new(),
        semantic_laws: vec![
            KindSemanticLaw::Terminal(KindTerminalBehavior::EmitsOnce),
            KindSemanticLaw::ValueContracts(vec![
                FrontValueContract {
                    location: FrontValueLocation::Input(port_id("value")),
                    contract: value.clone(),
                },
                FrontValueContract {
                    location: FrontValueLocation::Output(port_id("flow")),
                    contract: value.clone(),
                },
            ]),
        ],
        limits: CapabilityLimits {
            max_active_instances: 8,
            max_queue_items: 1,
            max_queue_bytes: value.maximum_bytes.max(1),
        },
    })
}
#[cfg(feature = "plot-catalog")]
pub fn install_flow_singleton_kind(
    value: &CheckedValueContract,
    schema: &StructuredInfoType,
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    let kind =
        flow_singleton_semantic_contract(value, schema).map_err(alloc::string::String::from)?;
    startup.insert(conduit_plot::KindSignature {
        kind: FLOW_SINGLETON_KIND.into(),
        startup_parameters: Vec::new(),
    })?;
    startup.insert_fore(FLOW_SINGLETON_KIND, kind.checked_front())?;
    profile
        .insert_kind(kind)
        .map_err(|error| alloc::format!("{error:?}"))
}
/// A singleton specialization whose retained schema travels in the Plan.
pub fn flow_singleton_configured_contract(
    value: &CheckedValueContract,
    schema: &StructuredInfoType,
) -> Result<Kind, &'static str> {
    let mut kind = flow_singleton_semantic_contract(value, schema)?;
    let encoded = super::flow_zip_schema::encode(schema)?;
    kind.kind_contract_revision = "conduit.flow/singleton-configured@1".into();
    kind.startup_parameters.push(FrontStartupParameter {
        name: "schema".into(),
        value_type: kind_id(TEXT_INFO_ID),
        has_default: true,
    });
    kind.configuration.push(KindConfigurationField {
        key: "schema".into(),
        default_value: ConfigurationValue::Text(encoded.clone()),
        rule: KindConfigurationRule::TextOneOf {
            values: vec![encoded],
        },
    });
    Ok(kind)
}

pub fn flow_singleton_configured_schema(
    configuration: &ConfigurationEntry,
) -> Result<StructuredInfoType, &'static str> {
    if configuration.key != "schema" {
        return Err("singleton requires its exact schema configuration");
    }
    super::flow_zip_schema::decode(&configuration.value)
}

#[cfg(feature = "plot-catalog")]
pub fn install_flow_singleton_configured_kind(
    value: &CheckedValueContract,
    schema: &StructuredInfoType,
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    let kind = flow_singleton_configured_contract(value, schema)?;
    let ConfigurationValue::Text(encoded) = &kind.configuration[0].default_value else {
        return Err("singleton schema must be canonical text".into());
    };
    startup.insert(conduit_plot::KindSignature {
        kind: FLOW_SINGLETON_KIND.into(),
        startup_parameters: vec![conduit_plot::StartupParameterSignature {
            name: "schema".into(),
            value_type: "Text".into(),
            default: Some(alloc::format!(r#""{encoded}""#)),
        }],
    })?;
    startup.insert_fore(FLOW_SINGLETON_KIND, kind.checked_front())?;
    profile
        .insert_kind(kind)
        .map_err(|error| alloc::format!("{error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_schema_and_value_extent_survive_explicit_temporal_lift() {
        let schema = StructuredInfoType::leaf(kind_id("value/u64")).unwrap();
        let value = CheckedValueContract::new(kind_id("value/u64"), 8, vec![]).unwrap();
        let kind = flow_singleton_semantic_contract(&value, &schema).unwrap();
        kind.validate().unwrap();
        assert_eq!(kind.inputs[0].temporal, PortTemporal::Value);
        assert_eq!(
            kind.outputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
        assert!(kind
            .value_contracts()
            .iter()
            .all(|contract| contract.contract == value));
        assert!(flow_singleton_semantic_contract(
            &value,
            &StructuredInfoType::leaf(kind_id("value/u8")).unwrap()
        )
        .is_err());
    }
    #[test]
    fn nominal_envelope_identity_supported_without_retagging_raw_leaf() {
        let schema = StructuredInfoType::leaf(kind_id("example/owned-measurement@1")).unwrap();
        let value =
            CheckedValueContract::new(schema.profile().unwrap().value_kind().clone(), 256, vec![])
                .unwrap();
        let kind = flow_singleton_configured_contract(&value, &schema).unwrap();
        kind.validate().unwrap();
        assert_eq!(kind.inputs[0].value_kind, value.value_kind);
        assert_eq!(kind.outputs[0].value_kind, value.value_kind);
        assert_eq!(
            kind.outputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
        let raw =
            CheckedValueContract::new(kind_id("example/owned-measurement@1"), 256, vec![]).unwrap();
        let old = flow_singleton_configured_contract(&raw, &schema).unwrap();
        assert_ne!(old.inputs[0].value_kind, kind.inputs[0].value_kind);
        let foreign = StructuredInfoType::leaf(kind_id("example/foreign@1")).unwrap();
        assert!(flow_singleton_configured_contract(&value, &foreign).is_err());
    }
}
