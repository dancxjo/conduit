//! Exact finite conversion of one collection Value into a closing Flow.
#[cfg(feature = "plot-catalog")]
use alloc::string::String;
use alloc::vec;
use conduit_core::*;

pub const FLOW_TRAVERSE_KIND: &str = "flow/traverse";
pub const FLOW_TRAVERSE_REVISION: &str = "conduit.flow/traverse@1";

pub fn flow_traverse_shape(collection: &StructuredInfoType) -> Result<(KindId, u16), &'static str> {
    let mut shape = collection.shape();
    while let StructuredInfoTypeShape::Nominal { representation, .. } = shape {
        shape = representation.shape();
    }
    let (element, capacity) = match shape {
        StructuredInfoTypeShape::Collection { element, length } => (element, length),
        StructuredInfoTypeShape::Sequence {
            element,
            maximum_items,
            ..
        } => (element, maximum_items),
        _ => return Err("flow/traverse needs a finite collection Type"),
    };
    let kind = match element.shape() {
        StructuredInfoTypeShape::Leaf(kind) => kind.clone(),
        _ => element
            .profile()
            .map_err(|_| "invalid traversal element Type")?
            .value_kind()
            .clone(),
    };
    Ok((kind, capacity))
}

pub fn flow_traverse_semantic_contract(
    collection: &StructuredInfoType,
    input_maximum: u32,
    element: &CheckedValueContract,
) -> Result<Kind, &'static str> {
    let (kind, _) = flow_traverse_shape(collection)?;
    let encoded = collection
        .canonical_bytes()
        .map_err(|_| "invalid collection Type")?;
    if kind != element.value_kind {
        return Err("flow/traverse output Type differs from the exact element Type");
    }
    if (input_maximum as usize) < encoded.len() + 5
        || input_maximum as usize > MAXIMUM_STRUCTURED_CANONICAL_BYTES
        || element.maximum_bytes as usize > MAXIMUM_STRUCTURED_CANONICAL_BYTES
    {
        return Err("flow/traverse transport bound exceeds the finite profile");
    }
    let input = port_id("collection");
    let output = port_id("values");
    let collection_kind = collection
        .profile()
        .map_err(|_| "invalid collection profile")?
        .value_kind()
        .clone();
    let envelope = CheckedValueContract::new(collection_kind.clone(), input_maximum, vec![])
        .map_err(|_| "invalid collection envelope")?;
    let text = super::flow_zip_schema::encode(collection)
        .map_err(|_| "traversal Type exceeds the finite schema profile")?;
    Ok(Kind {
        startup_parameters: vec![FrontStartupParameter {
            name: "collection-type".into(),
            value_type: kind_id(TEXT_INFO_ID),
            has_default: true,
        }],
        shorthand: Some((input.clone(), output.clone())),
        kind_id: kind_id(FLOW_TRAVERSE_KIND),
        kind_contract_revision: KindIdentity::from(FLOW_TRAVERSE_REVISION),
        inputs: vec![PortDescriptor {
            port_id: input.clone(),
            value_kind: collection_kind,
            direction: PortDirection::Input,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        }],
        outputs: vec![PortDescriptor {
            port_id: output.clone(),
            value_kind: element.value_kind.clone(),
            direction: PortDirection::Output,
            temporal: PortTemporal::Flow { closes: true },
            abnormal_kind: None,
        }],
        configuration: vec![KindConfigurationField {
            key: "collection-type".into(),
            default_value: ConfigurationValue::Text(text.clone()),
            rule: KindConfigurationRule::TextOneOf { values: vec![text] },
        }],
        semantic_laws: vec![KindSemanticLaw::ValueContracts(vec![
            FrontValueContract {
                location: FrontValueLocation::Input(input),
                contract: envelope,
            },
            FrontValueContract {
                location: FrontValueLocation::Output(output),
                contract: element.clone(),
            },
        ])],
        limits: CapabilityLimits {
            max_active_instances: 8,
            max_queue_items: 2,
            max_queue_bytes: input_maximum.max(element.maximum_bytes),
        },
    })
}

pub fn flow_traverse_type(value: &ConfigurationValue) -> Result<StructuredInfoType, &'static str> {
    super::flow_zip_schema::decode(value).map_err(|_| "invalid traversal Type")
}

#[cfg(feature = "plot-catalog")]
pub fn install_flow_traverse_kind(
    collection: &StructuredInfoType,
    input_maximum: u32,
    element: &CheckedValueContract,
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), String> {
    let kind = flow_traverse_semantic_contract(collection, input_maximum, element)?;
    let ConfigurationValue::Text(text) = &kind.configuration[0].default_value else {
        return Err("invalid traversal Type configuration".into());
    };
    startup.insert(conduit_plot::KindSignature {
        kind: FLOW_TRAVERSE_KIND.into(),
        startup_parameters: vec![conduit_plot::StartupParameterSignature {
            name: "collection-type".into(),
            value_type: "Text".into(),
            default: Some(alloc::format!(r#""{text}""#)),
        }],
    })?;
    startup.insert_fore(FLOW_TRAVERSE_KIND, kind.checked_front())?;
    profile
        .insert_kind(kind)
        .map_err(|error| alloc::format!("{error:?}"))
}
