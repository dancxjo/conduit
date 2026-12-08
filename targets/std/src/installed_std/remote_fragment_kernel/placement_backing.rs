//! Clone backing for the retained provider table on the measured remote profiles.
use conduit_core::{
    CharacteristicValue, CharacteristicValueKind, ConfigurationValue, KindConfigurationRule,
    PlannedGear,
};
use std::mem::{size_of, size_of_val};
use std::sync::atomic::AtomicUsize;

pub(super) fn table_clone_bytes(placements: &[PlannedGear]) -> Option<usize> {
    // Arc's two counters followed by its Vec payload. The Vec owns the entries.
    let mut bytes = (2 * size_of::<AtomicUsize>() + size_of::<Vec<PlannedGear>>())
        .checked_add(size_of_val(placements))?;
    for placement in placements {
        bytes = bytes.checked_add(placement_clone_bytes(placement)?)?;
    }
    Some(bytes)
}

fn placement_clone_bytes(placement: &PlannedGear) -> Option<usize> {
    let PlannedGear {
        placement_id,
        gear_id,
        kind_id,
        kind_contract_revision,
        source_span: _,
        execution_profile_id,
        configuration,
        host_id,
        boot_id,
        offer_generation: _,
        capability_id,
        implementation_id,
        artifact_id,
        base,
        limits: _,
        realization_characteristics,
        realization_properties,
        inputs,
        outputs,
        semantic_contract,
        terminal_transductions,
        host_calls,
        resources,
        authority,
        pool_references,
    } = placement;
    if !terminal_transductions.is_empty() {
        return None;
    }
    let mut bytes = 0usize;
    let mut add = |amount| {
        bytes = bytes.checked_add(amount)?;
        Some(())
    };
    for id in [
        placement_id.as_str(),
        gear_id.as_str(),
        kind_id.as_str(),
        kind_contract_revision.as_str(),
        execution_profile_id.as_str(),
        host_id.as_str(),
        boot_id.as_str(),
        capability_id.as_str(),
        implementation_id.as_str(),
        artifact_id.as_str(),
    ] {
        add(id.len())?;
    }
    if let Some(base) = base {
        for id in [
            base.base_id.as_str(),
            base.provider_instance_id.as_str(),
            base.implementation_id.as_str(),
            base.mechanism_family.as_str(),
        ] {
            add(id.len())?;
        }
    }
    add(size_of_val(realization_characteristics.as_slice()))?;
    for characteristic in realization_characteristics {
        let definition = &characteristic.definition;
        add(definition.characteristic_id.as_str().len())?;
        add(definition.human_name.len())?;
        add(definition.help.len())?;
        if let CharacteristicValueKind::Categorical { allowed_labels, .. } = &definition.value_kind
        {
            add(size_of_val(allowed_labels.as_slice()))?;
            for label in allowed_labels {
                add(label.len())?;
            }
        }
        if let CharacteristicValue::Categorical(value) = &characteristic.value {
            add(value.len())?;
        }
    }
    add(size_of_val(realization_properties.as_slice()))?;
    for property in realization_properties {
        add(property.clone_backing_bytes()?)?;
    }
    add(size_of_val(authority.as_slice()))?;
    for grant in authority {
        for field in [
            grant.grant_id.as_str(),
            grant.contract_id.as_str(),
            grant.host_call_contract_id.as_str(),
            grant.subject_kind.as_str(),
            grant.host_id.as_str(),
            grant.boot_id.as_str(),
            grant.capability_id.as_str(),
        ] {
            add(field.len())?;
        }
    }
    add(size_of_val(configuration.as_slice()))?;
    for entry in configuration {
        add(entry.key.len())?;
        add(configuration_value_bytes(&entry.value)?)?;
    }
    add(size_of_val(semantic_contract.configuration.as_slice()))?;
    for field in &semantic_contract.configuration {
        add(field.key.len())?;
        add(configuration_value_bytes(&field.default_value)?)?;
        match &field.rule {
            KindConfigurationRule::Any
            | KindConfigurationRule::U64Range { .. }
            | KindConfigurationRule::I64Range { .. }
            | KindConfigurationRule::DurationMillis { .. }
            | KindConfigurationRule::TextBytes { .. }
            | KindConfigurationRule::DataLabel { .. } => {}
            KindConfigurationRule::Structured { profile } => add(profile.as_str().len())?,
            KindConfigurationRule::TextOneOf { values } => {
                add(size_of_val(values.as_slice()))?;
                for value in values {
                    add(value.len())?;
                }
            }

            _ => return None,
        }
    }
    add(size_of_val(semantic_contract.laws.as_slice()))?;
    for law in &semantic_contract.laws {
        match law {
            conduit_core::KindSemanticLaw::Terminal(_) => {}
            conduit_core::KindSemanticLaw::ValueContracts(contracts) => {
                add(size_of_val(contracts.as_slice()))?;
                for value in contracts {
                    if !value.contract.constraints.is_empty() {
                        return None;
                    }
                    use conduit_core::FrontValueLocation::*;
                    let name = match &value.location {
                        Startup(name) => name.as_str(),
                        Input(port) | Output(port) | InputAbnormal(port) | OutputAbnormal(port) => {
                            port.as_str()
                        }
                    };
                    add(name.len())?;
                    add(value.contract.value_kind.as_str().len())?;
                }
            }
            conduit_core::KindSemanticLaw::RealizationRequirement {
                property_profile,
                configuration_key,
            } => {
                add(property_profile.as_str().len())?;
                add(configuration_key.len())?;
            }
            _ => return None,
        }
    }
    add(size_of_val(inputs.as_slice()))?;
    add(size_of_val(outputs.as_slice()))?;
    for port in inputs.iter().chain(outputs) {
        add(port.port_id.as_str().len())?;
        add(port.value_kind.as_str().len())?;
        if let Some(kind) = &port.abnormal_kind {
            add(kind.as_str().len())?;
        }
    }
    add(size_of_val(host_calls.as_slice()))?;
    for call in host_calls {
        add(call.contract_id.as_str().len())?;
        if let Some(kind) = &call.target_kind {
            add(kind.as_str().len())?;
        }
    }
    add(size_of_val(resources.as_slice()))?;
    for resource in resources {
        if resource.protected.is_some() {
            return None;
        }
        add(resource.pool_id.as_str().len())?;
        add(resource.class_id.as_str().len())?;
        if let Some(content) = &resource.content {
            add(content.clone_backing_bytes()?)?;
        }
        if let Some(compute) = &resource.compute {
            add(compute.architecture_base_id.as_str().len())?;
            if let Some(group) = &compute.topology_group_id {
                add(group.as_str().len())?;
            }
            if let Some(class) = &compute.performance_class {
                add(class.as_str().len())?;
            }
        }
    }
    add(size_of_val(pool_references.as_slice()))?;
    for pool in pool_references {
        add(pool.as_str().len())?;
    }
    Some(bytes)
}

fn configuration_value_bytes(value: &ConfigurationValue) -> Option<usize> {
    match value {
        ConfigurationValue::Bool(_) | ConfigurationValue::U64(_) | ConfigurationValue::I64(_) => {
            Some(0)
        }
        ConfigurationValue::Text(text) => Some(text.len()),
        ConfigurationValue::Structured(value) => value.clone_backing_bytes(),
        _ => None,
    }
}
