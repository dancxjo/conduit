//! Clone backing for the retained provider table on the measured remote profiles.
use conduit_core::{ConfigurationValue, KindConfigurationRule, PlannedGear};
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
    if !realization_characteristics.is_empty()
        || !realization_properties.is_empty()
        || !terminal_transductions.is_empty()
        || !authority.is_empty()
    {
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
            _ => return None,
        }
    }
    add(size_of_val(semantic_contract.laws.as_slice()))?;
    for law in &semantic_contract.laws {
        let conduit_core::KindSemanticLaw::ValueContracts(contracts) = law else {
            return None;
        };
        add(size_of_val(contracts.as_slice()))?;
        for value in contracts {
            if !value.contract.constraints.is_empty() {
                return None;
            }
            use conduit_core::FrontValueLocation::*;
            let name = match &value.location {
                Startup(name) => name.as_str(),
                Input(port) | Output(port) | InputAbnormal(port) | OutputAbnormal(port) => port.as_str(),
            };
            add(name.len())?;
            add(value.contract.value_kind.as_str().len())?;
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
        if resource.protected.is_some() || resource.content.is_some() {
            return None;
        }
        add(resource.pool_id.as_str().len())?;
        add(resource.class_id.as_str().len())?;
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
        _ => None,
    }
}
