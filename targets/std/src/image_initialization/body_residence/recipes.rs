//! Only the actual reviewed State/Some(ResourceRef)/JSON software recipes.
use super::*;
use conduit_plot::{CheckedGear, PreparedPortableExpressionEvaluator};
use core::mem::size_of;
fn initial(gear: &CheckedGear) -> Result<&[u8], String> {
    match gear
        .configuration
        .iter()
        .find(|c| c.key == "initial")
        .map(|c| &c.value)
    {
        Some(ConfigurationValue::Structured(v)) if v.canonical_value().len() <= 1024 => {
            Ok(v.canonical_value())
        }
        _ => Err("Body State requires one bounded canonical initializer".into()),
    }
}
fn program(gear: &CheckedGear) -> Result<&str, String> {
    match gear.configuration.as_slice() {
        [ConfigurationEntry {
            key,
            value: ConfigurationValue::Text(encoded),
        }] if key == "program" => Ok(encoded),
        _ => Err("Body expression requires its exact canonical program".into()),
    }
}
pub(super) fn recipe_scratch(
    source: &ExpandedAuthoringPlot,
    software: &[CapabilityOffer],
    recording: Option<&crate::RecordingSelection>,
) -> Result<usize, String> {
    let mut bytes = 0usize;
    let mut states = 0;
    let mut expressions = 0;
    let mut snapshots = 0;
    for gear in &source.expanded.gears {
        let offer = software
            .iter()
            .find(|o| o.kind_id == gear.kind_id)
            .ok_or("Body software absent from supplied exact recipes")?;
        let next = match offer.implementation.implementation_id.as_str() {
            STATE_VALUE_DURABLE_STD_IMPLEMENTATION => {
                states += 1;
                let encoded = initial(gear)?;
                let layout = StructuredInfoValue::state_initialization_layout(encoded)
                    .ok_or("Body State initializer lacks a preparation receipt")?;
                // Decoder/validator overlap from Core; source Kind, its cloned
                // semantic contract and final offer coexist during construction.
                // Profile/initializer serializers are each bounded by the full
                // original initializer; reserve their four independent buffers.
                layout.preparation_peak_bytes
                    + size_of::<StructuredInfoValue>()
                    + size_of::<PreparedStructuredValueValidator>()
                    + 3 * state_descriptor_bytes(encoded.len())
                    + 4 * encoded.len()
            }
            PURE_EXPRESSION_LOCAL_IMPLEMENTATION => {
                expressions += 1;
                let wire =
                    QualifiedExpressionProgramStorage::resource_reference_some_hex(program(gear)?)
                        .map_err(|e| format!("Body expression wire receipt: {e:?}"))?;
                let contract = conduit_semantic_catalog::QualifiedSomeExpressionContractStorage::for_canonical_hex(program(gear)?).map_err(|e| format!("Body expression contract receipt: {e:?}"))?;
                wire.preparation_bytes + contract.preparation_bytes + wire.decoded_program_bytes
            }
            JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION | JSON_SNAPSHOT_READ_IMPLEMENTATION => {
                snapshots += 1;
                JSON_SNAPSHOT_PREPARATION_BYTES as usize
            }
            crate::json_snapshot_selection::recording::IMPLEMENTATION => {
                snapshots += 1;
                let _producer = recording.ok_or("recording producer selection absent")?;
                offer
                    .resource_requirements
                    .iter()
                    .find(|r| r.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS)
                    .map(|r| r.units as usize)
                    .ok_or("recording scratch requirement absent")?
            }
            _ => return Err("Body software implementation is not a reviewed recipe".into()),
        };
        bytes = bytes
            .checked_add(next)
            .ok_or("Body recipe preparation overflow")?;
    }
    if states != 1 || expressions > 1 || snapshots > 1 {
        return Err("Body residence requires one exact Body State".into());
    }
    Ok(bytes)
}
pub(super) fn validate_recipe(
    gear: &CheckedGear,
    offer: &CapabilityOffer,
    selected: Option<&SelectedJsonSnapshotResidence>,
    recording: Option<&crate::RecordingSelection>,
) -> Result<(), String> {
    let expected = match offer.implementation.implementation_id.as_str() {
        STATE_VALUE_DURABLE_STD_IMPLEMENTATION => {
            if !gear.configuration.iter().any(|c| {
                c.key == "retained-duration"
                    && matches!(&c.value, ConfigurationValue::Text(s) if s == "body")
            }) || !gear
                .configuration
                .iter()
                .any(|c| c.key == "maximum-bytes" && c.value == ConfigurationValue::U64(1024))
                || gear.startup_parameters.len() != 1
            {
                return Err("Body State requires exact life/1KiB checked meaning".into());
            }
            let value = StructuredInfoValue::from_canonical_bytes(initial(gear)?)
                .map_err(|e| format!("Body State initializer: {e:?}"))?;
            PreparedStructuredValueValidator::new(value.value_type(), 1024)
                .map_err(|e| format!("Body State validator: {e:?}"))?;
            state_value_durable_std_offer(
                gear.startup_parameters[0].value_type.as_str(),
                value.value_type(),
                &value,
            )
            .map_err(|e| format!("Body State recipe: {e:?}"))?
        }
        PURE_EXPRESSION_LOCAL_IMPLEMENTATION => {
            let encoded = program(gear)?;
            let wire = QualifiedExpressionProgramStorage::resource_reference_some_hex(encoded)
                .map_err(|e| format!("Body expression wire: {e:?}"))?;
            let program = PortableExpressionProgram::from_qualified_resource_reference_some_hex(
                encoded,
                wire.preparation_bytes,
            )
            .map_err(|e| format!("Body expression decode: {e:?}"))?;
            let receipt =
                conduit_semantic_catalog::QualifiedSomeExpressionContractStorage::for_program(
                    &program,
                )
                .map_err(|e| format!("Body expression contract: {e:?}"))?;
            let kind =
                conduit_semantic_catalog::prepare_qualified_resource_reference_some_contract(
                    &program,
                    PortTemporal::Value,
                    receipt.preparation_bytes,
                )
                .map_err(|e| format!("Body expression descriptor: {e:?}"))?;
            let prepared =
                PreparedPortableExpressionEvaluator::new_qualified_resource_reference_some(
                    &program,
                    wire.evaluator.preparation_bytes,
                )
                .map_err(|e| format!("Body expression evaluator: {e:?}"))?;
            drop(prepared);
            let mut capability = String::with_capacity("std/local/".len() + kind.kind_id.0.len());
            capability.push_str("std/local/");
            capability.push_str(kind.kind_id.as_str());
            BackOfferBuilder::new(
                kind,
                Back {
                    capability_id: capability.into(),
                    execution_profile_id: PURE_EXPRESSION_LOCAL_PROFILE.into(),
                    implementation_id: PURE_EXPRESSION_LOCAL_IMPLEMENTATION.into(),
                    artifact_id: PURE_EXPRESSION_LOCAL_ARTIFACT.into(),
                    host_calls: Vec::new(),
                    resource_requirements: Vec::new(),
                    authority_requirements: Vec::new(),
                },
            )
            .build()
        }
        JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
        | JSON_SNAPSHOT_READ_IMPLEMENTATION
        | crate::json_snapshot_selection::recording::IMPLEMENTATION => {
            let selected = selected.ok_or("Body JSON recipe lacks retained selection")?;
            let content = content(selected);
            let expected = if offer.implementation.implementation_id.as_str()
                == crate::json_snapshot_selection::recording::IMPLEMENTATION
            {
                recording
                    .ok_or("recording producer selection absent")?
                    .offer_for(content, selected.reference())?
            } else {
                if recording.is_some() {
                    return Err("recording selection requires recording Back".into());
                }
                json_snapshot_offer(content)?
            };
            let [ConfigurationEntry {
                key,
                value: ConfigurationValue::Text(reference),
            }] = gear.configuration.as_slice()
            else {
                return Err("Body JSON Source configuration is not exact reference Text".into());
            };
            if key != "reference" || !canonical_reference_matches(reference, selected.reference()) {
                return Err("Body JSON Source reference differs from original selection".into());
            }
            expected
        }
        _ => return Err("Body software recipe unsupported".into()),
    };
    if expected != *offer
        || gear.kind_id != offer.kind_id
        || gear.inputs != offer.inputs
        || gear.outputs != offer.outputs
    {
        return Err(
            "Body supplied software differs from checked Source and known runtime recipe".into(),
        );
    }
    Ok(())
}
fn content(selected: &SelectedJsonSnapshotResidence) -> ResourceContentRequirement {
    let reference = selected.reference();
    let write = selected.authority().host_call_contract_id.as_str() == JSON_SNAPSHOT_PUBLISH_CALL;
    ResourceContentRequirement {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        maximum_bytes: 4096,
        maximum_items: 1,
        retention: ResourceRetention::ExternalDurable,
        sharing: ResourceSharing::SingleWriterPublished,
        access: if write {
            ResourceAccessMode::WriteCandidatePublish
        } else {
            ResourceAccessMode::ReadPublished
        },
        generation_slots: 1,
        reader_leases: 1,
        publication_slots: u16::from(write),
        sensitive: true,
    }
}
pub(super) fn entries(
    config: &StdHostConfig,
    image: &HostImage,
    checked: &CheckedHostConfiguration,
    state: &conduit_host_make::BaseSelection,
    software: &[CapabilityOffer],
    selected: Option<&SelectedJsonSnapshotResidence>,
) -> Result<(Vec<BaseProviderEntry>, Vec<CapabilityOffer>), String> {
    let state_preparation = parameter(checked, BODY_STATE_DIRECTORY_BASE, "preparation-pool")?;
    let json_preparation = selected
        .map(|_| parameter(checked, JSON_SNAPSHOT_BASE, "preparation-pool"))
        .transpose()?;
    if state_preparation.is_empty()
        || state_preparation.len() > 128
        || json_preparation.is_some_and(|p| p.is_empty() || p.len() > 128 || p == state_preparation)
    {
        return Err("Body directory preparation pools must be explicit and distinct".into());
    }
    let json_memory = software
        .iter()
        .filter(|offer| {
            matches!(
                offer.implementation.implementation_id.as_str(),
                JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
                    | JSON_SNAPSHOT_READ_IMPLEMENTATION
                    | crate::json_snapshot_selection::recording::IMPLEMENTATION
            )
        })
        .flat_map(|offer| offer.resource_requirements.iter())
        .find(|requirement| requirement.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS)
        .map(|requirement| requirement.units)
        .unwrap_or(JSON_SNAPSHOT_PREPARATION_BYTES);
    let mut preparation_counts = [0usize; 2];
    let mut entries = Vec::with_capacity(1 + usize::from(selected.is_some()));
    let mut standalone = Vec::with_capacity(1);
    let mut state_entry = entry(config, state);
    state_entry.capabilities = Vec::with_capacity(software.len());
    state_entry.resources = Vec::with_capacity(image.manifest.resource_budgets.len());
    for offer in software {
        if offer.implementation.implementation_id.as_str() == STATE_VALUE_DURABLE_STD_IMPLEMENTATION
        {
            state_entry.capabilities.push(offer.clone());
        } else if offer.implementation.implementation_id.as_str()
            == PURE_EXPRESSION_LOCAL_IMPLEMENTATION
        {
            standalone.push(offer.clone());
        }
    }
    let mut json_entry = selected
        .map(|_| {
            exact_base(image, JSON_SNAPSHOT_BASE, JSON_SNAPSHOT_DIRECTORY_DRIVER)
                .map(|base| entry(config, base))
        })
        .transpose()?;
    if let Some(json) = &mut json_entry {
        json.capabilities = Vec::with_capacity(software.len());
        json.resources = Vec::with_capacity(image.manifest.resource_budgets.len());
        for offer in software {
            if matches!(
                offer.implementation.implementation_id.as_str(),
                JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
                    | JSON_SNAPSHOT_READ_IMPLEMENTATION
                    | crate::json_snapshot_selection::recording::IMPLEMENTATION
            ) {
                json.capabilities.push(offer.clone());
            }
        }
    }
    let mut state_slots = 0;
    let mut json_slots = 0;
    for pool in &image.manifest.resource_budgets {
        let mut resource = resource_offer(&pool.id, &pool.class, pool.slots);
        match pool.class.as_str() {
            TIMER_RESOURCE_CLASS => continue,
            STATE_VALUE_DURABLE_RESOURCE_CLASS if pool.slots == 1 && pool.bytes >= 1024 => {
                state_slots += 1;
                state_entry.resources.push(resource);
            }
            RUNTIME_MEMORY_RESOURCE_CLASS
                if pool.bytes >= u64::from(pool.slots) && pool.slots > 0 =>
            {
                if pool.id == state_preparation {
                    preparation_counts[0] += 1;
                    state_entry.resources.push(resource);
                } else if json_preparation == Some(pool.id.as_str()) && pool.slots >= json_memory {
                    preparation_counts[1] += 1;
                    json_entry
                        .as_mut()
                        .ok_or("JSON preparation Base absent")?
                        .resources
                        .push(resource);
                } else {
                    return Err("Body preparation pool is unselected or undersized".into());
                }
            }
            JSON_SNAPSHOT_ACCESS_CLASS if pool.slots == 1 && pool.bytes >= 4096 => {
                let selected = selected.ok_or("unselected JSON content budget")?;
                resource.content = Some(ResourceContentOffer {
                    contract: content(selected),
                    owner_host: config.host_id.clone(),
                    owner_boot: config.boot_id.clone(),
                    base_id: selected.base_id().clone(),
                    residence_profile: JSON_SNAPSHOT_RESIDENCE.into(),
                });
                json_entry
                    .as_mut()
                    .ok_or("JSON Base missing")?
                    .resources
                    .push(resource);
                json_slots += 1;
            }
            _ => return Err("Body residence has unsupported or undersized resource pool".into()),
        }
    }
    if preparation_counts != [1, usize::from(selected.is_some())]
        || state_slots != 1
        || json_slots != usize::from(selected.is_some())
        || !state_entry
            .resources
            .iter()
            .any(|r| r.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS)
    {
        return Err("Body residence requires exact State/content and preparation pools".into());
    }
    entries.push(state_entry);
    if let Some(json) = json_entry {
        entries.push(json);
    }
    Ok((entries, standalone))
}
fn entry(config: &StdHostConfig, base: &conduit_host_make::BaseSelection) -> BaseProviderEntry {
    BaseProviderEntry {
        base_id: base.id.as_str().into(),
        provider_instance_id: provider_id(config, base).into(),
        provider_generation: config.offer_generation.0,
        implementation_id: base.driver.as_str().into(),
        mechanism_family: base.kind.as_str().into(),
        enforcement_class: BaseEnforcementClass::Cooperative,
        lifecycle: BaseLifecycle::Ready,
        capabilities: Vec::new(),
        resources: Vec::new(),
    }
}

fn state_descriptor_bytes(encoded: usize) -> usize {
    let profile = "structured-info/profile-".len() + 64 + "@1".len();
    size_of::<CapabilityOffer>()
        + size_of::<FrontStartupParameter>()
        + 2 * size_of::<PortDescriptor>()
        + size_of::<KindConfigurationField>()
        + 2 * size_of::<HostCallRequirement>()
        + size_of::<ResourceRequirement>()
        + 6 * profile
        + encoded
        + "initialinitialnextcurrentnextcurrent".len()
        + 2 * ("std-state-value-".len() + profile)
        + STATE_VALUE_KIND.len()
        + STATE_VALUE_REVISION.len()
        + STATE_VALUE_DURABLE_STD_PROFILE.len()
        + STATE_VALUE_DURABLE_STD_IMPLEMENTATION.len()
        + STATE_VALUE_DURABLE_STD_ARTIFACT.len()
        + STATE_VALUE_DURABLE_RESOURCE_CLASS.len()
        + STATE_VALUE_DURABLE_COMMIT_HOST_CALL.len()
        + STATE_VALUE_DURABLE_RECOVER_HOST_CALL.len()
}

fn provider_id(config: &StdHostConfig, base: &conduit_host_make::BaseSelection) -> String {
    let mut id =
        String::with_capacity(config.host_id.0.len() + config.boot_id.0.len() + base.id.len() + 2);
    id.push_str(config.host_id.as_str());
    id.push('/');
    id.push_str(config.boot_id.as_str());
    id.push('/');
    id.push_str(&base.id);
    id
}

/// This profile admits only the exact direct HostCall/Resource leaves from the
/// reviewed recipes. It does not traverse an externally extensible catalogue DAG.
pub(super) fn preflight_catalog(
    catalog: &MakeCatalog,
    software: &[CapabilityOffer],
) -> Result<(), String> {
    use conduit_host_make::PrerequisiteNode;
    for offer in software {
        let metadata = catalog
            .implementations
            .get(offer.implementation.implementation_id.as_str())
            .ok_or("Body recipe implementation metadata absent")?;
        if metadata.kind != offer.kind_id.as_str()
            || metadata.contract_revision != offer.kind_contract_revision.as_str()
            || metadata.prerequisites.len()
                != offer.host_calls.len() + offer.resource_requirements.len()
        {
            return Err("Body recipe metadata differs from exact direct prerequisites".into());
        }
        for (i, node) in metadata.prerequisites.iter().enumerate() {
            let exact = match node {
                PrerequisiteNode::HostCall(value) => offer
                    .host_calls
                    .iter()
                    .any(|p| p.contract_id.as_str() == value),
                PrerequisiteNode::Resource(value) => offer
                    .resource_requirements
                    .iter()
                    .any(|p| p.class_id.as_str() == value),
                _ => false,
            };
            if !exact
                || metadata.prerequisites[..i].contains(node)
                || catalog
                    .dependencies
                    .get(node)
                    .is_some_and(|nodes| !nodes.is_empty())
            {
                return Err("Body recipe prerequisite is not an exact terminal leaf".into());
            }
        }
    }
    Ok(())
}

pub(super) fn canonical_reference_matches(hex: &str, reference: &BoundedResourceRef) -> bool {
    // The caller admits this finite encoding buffer before this helper runs.
    let mut bytes = Vec::with_capacity(MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES);
    if reference.encode_into(&mut bytes).is_err() {
        return false;
    }
    let n = bytes.len();
    hex.len() == 2 * n
        && hex
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .zip(&bytes[..n])
            .all(|(pair, b)| {
                pair[0] == b"0123456789abcdef"[(b >> 4) as usize]
                    && pair[1] == b"0123456789abcdef"[(b & 15) as usize]
            })
}

#[cfg(test)]
mod catalog_tests;
