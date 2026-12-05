//! Source-specific known hosted recipes for an explicitly selected residence.
//! This checks inert Make material; it opens no directory and grants no use.
use conduit_core::*;
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    verify_configuration_image, verify_image_binding, BuildInputs, CheckedHostConfiguration,
    HostImage, ImplementationMetadata, MakeCatalog, PrerequisiteNode,
};
use conduit_plot::{ExpandedAuthoringPlot, PortableExpressionProgram};
use conduit_std_offers::*;

pub(crate) struct Prepared {
    pub(crate) checked: CheckedHostConfiguration,
    pub(crate) source: ExpandedAuthoringPlot,
    pub(crate) software: Vec<CapabilityOffer>,
    pub(crate) catalog: MakeCatalog,
    pub(crate) image: HostImage,
}
fn debug(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}
fn register(catalog: &mut MakeCatalog, offer: &CapabilityOffer) -> Result<(), String> {
    let mut prerequisites = offer
        .host_calls
        .iter()
        .map(|r| PrerequisiteNode::HostCall(r.contract_id.as_str().into()))
        .chain(
            offer
                .resource_requirements
                .iter()
                .map(|r| PrerequisiteNode::Resource(r.class_id.as_str().into())),
        )
        .collect::<Vec<_>>();
    prerequisites.sort();
    prerequisites.dedup();
    let metadata = ImplementationMetadata {
        kind: offer.kind_id.as_str().into(),
        contract_revision: offer.kind_contract_revision.as_str().into(),
        targets: vec!["std/x86_64/computer".into()],
        prerequisites,
    };
    let id = offer.implementation.implementation_id.as_str();
    if catalog
        .implementations
        .get(id)
        .is_some_and(|old| old != &metadata)
    {
        return Err("residence recipe conflicts with existing implementation metadata".into());
    }
    catalog.implementations.insert(id.into(), metadata);
    Ok(())
}
fn bounded_image(image: &HostImage) -> Result<(), String> {
    let mut bytes = [0u8; 64 * 1024];
    let length = {
        let mut writer = std::io::Cursor::new(bytes.as_mut_slice());
        serde_json::to_writer(&mut writer, image)
            .map_err(|_| "residence IMAGE exceeds finite64KiB frame")?;
        writer.position() as usize
    };
    verify_image_binding(image, &bytes[..length]).map_err(debug)
}
/// Derive recipes solely from the explicitly checked workset and operator Make
/// configuration. The eventual initializer separately acquires real custody.
pub(super) fn prepare(
    host_source: &str,
    workset_source: &str,
    image: Option<&HostImage>,
) -> Result<Prepared, String> {
    prepare_selected(host_source, workset_source, image, None)
}

#[cfg(test)]
pub(super) fn prepare_recording(
    host_source: &str,
    workset_source: &str,
    image: Option<&HostImage>,
    producer: &conduit_std_host::RecordingSelection,
) -> Result<Prepared, String> {
    prepare_selected(host_source, workset_source, image, Some(producer))
}

fn prepare_selected(
    host_source: &str,
    workset_source: &str,
    image: Option<&HostImage>,
    producer: Option<&conduit_std_host::RecordingSelection>,
) -> Result<Prepared, String> {
    if host_source.len() > 16 * 1024 || workset_source.len() > 16 * 1024 {
        return Err("residence Host/workset Source exceeds16KiB".into());
    }
    let source = crate::plot_source::parse(workset_source)?.expand_entry_for_authoring()?;
    source.expanded.validate_expansion().map_err(debug)?;
    source.validate_boundary_provenance().map_err(debug)?;
    if !source.expanded.activations.is_empty()
        || source.abnormal_export.is_some()
        || !(1..=3).contains(&source.expanded.gears.len())
    {
        return Err("residence requires its finite one-Plot known recipe".into());
    }
    let mut configuration = parse_host_configuration_conduit(host_source).map_err(debug)?;
    if configuration.bases.iter().any(|base| {
        !matches!(
            base.kind.as_str(),
            BODY_STATE_DIRECTORY_BASE | JSON_SNAPSHOT_BASE | "timer/monotonic"
        )
    }) {
        return Err("residence Host declares unrelated Base equipment".into());
    }
    if configuration
        .bases
        .iter()
        .filter(|b| b.kind == BODY_STATE_DIRECTORY_BASE)
        .count()
        != 1
    {
        return Err("residence requires exactly one explicit Body State Base".into());
    }
    let mut json = configuration
        .bases
        .iter()
        .filter(|b| b.kind == JSON_SNAPSHOT_BASE);
    let selected_json = json.next();
    if json.next().is_some() {
        return Err("residence JSON Base is ambiguous".into());
    }
    let reference = selected_json
        .map(|base| {
            let values = &base
                .initialization
                .as_ref()
                .ok_or("JSON initialization absent")?
                .values;
            let text = |key| {
                values
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| format!("JSON initialization requires {key}"))
            };
            if text("operation")? != "publish" || text("admission")? != "operator-admitted" {
                return Err("residence requires explicit operator-admitted publication".into());
            }
            super::body_residence::reference(text("reference")?)
        })
        .transpose()?;
    let mut software = Vec::with_capacity(3);
    let mut state_count = 0;
    let mut json_count = 0;
    for gear in &source.expanded.gears {
        let offer = if gear.kind_id.as_str() == STATE_VALUE_KIND {
            state_count += 1;
            let entry = |key| {
                gear.configuration
                    .iter()
                    .find(|e| e.key == key)
                    .map(|e| &e.value)
                    .ok_or_else(|| format!("State requires {key}"))
            };
            if entry("maximum-bytes")? != &ConfigurationValue::U64(1024)
                || entry("retained-duration")? != &ConfigurationValue::Text("body".into())
            {
                return Err("residence State requires exact1KiB Body retention".into());
            }
            let ConfigurationValue::Structured(encoded) = entry("initial")? else {
                return Err("State requires canonical structured initial".into());
            };
            let initial = StructuredInfoValue::from_canonical_bytes(encoded.canonical_value())
                .map_err(debug)?;
            let expected = optional_info_type(
                StructuredInfoType::leaf(kind_id(RESOURCE_REFERENCE_INFO_ID)).map_err(debug)?,
            )
            .map_err(debug)?;
            if initial.value_type() != &expected {
                return Err("State is not optional ResourceRef".into());
            }
            let [startup] = gear.startup_parameters.as_slice() else {
                return Err("State requires exact typed startup parameter".into());
            };
            state_value_durable_std_offer(startup.value_type.as_str(), &expected, &initial)
                .map_err(debug)?
        } else if matches!(
            gear.kind_id.as_str(),
            conduit_semantic_catalog::SNAPSHOT_PUBLISH_KIND
                | conduit_semantic_catalog::ENVIRONMENT_RECORDING_PUBLISH_KIND
        ) {
            let recording = gear.kind_id.as_str()
                == conduit_semantic_catalog::ENVIRONMENT_RECORDING_PUBLISH_KIND;
            if recording != producer.is_some() {
                return Err("recording Source requires exact retained producer selection".into());
            }
            json_count += 1;
            let reference = reference
                .as_ref()
                .ok_or("publication has no explicit Root reference")?;
            let [entry] = gear.configuration.as_slice() else {
                return Err(
                    "publication requires exactly its canonical reference configuration".into(),
                );
            };
            let ConfigurationValue::Text(encoded) = &entry.value else {
                return Err("publication reference is not Text".into());
            };
            if entry.key != "reference" || super::body_residence::reference(encoded)? != *reference
            {
                return Err("publication Source differs from the Root-selected reference".into());
            }
            let content = ResourceContentRequirement {
                identity: reference.identity,
                version: reference.lifetime.version,
                content_profile: reference.content_profile.clone(),
                maximum_bytes: 4096,
                maximum_items: 1,
                retention: ResourceRetention::ExternalDurable,
                sharing: ResourceSharing::SingleWriterPublished,
                access: ResourceAccessMode::WriteCandidatePublish,
                generation_slots: 1,
                reader_leases: 1,
                publication_slots: 1,
                sensitive: true,
            };
            if let Some(producer) = producer {
                producer.offer_for(content, reference)?
            } else {
                json_snapshot_offer(content).map_err(debug)?
            }
        } else {
            let program = gear
                .configuration
                .iter()
                .find(|e| e.key == "program")
                .and_then(|e| {
                    if let ConfigurationValue::Text(v) = &e.value {
                        Some(v)
                    } else {
                        None
                    }
                })
                .ok_or("residence gear is not a known pure expression")?;
            let program = PortableExpressionProgram::from_canonical_hex(program).map_err(debug)?;
            pure_expression_local_offer(&program).map_err(debug)?
        };
        if offer.kind_id != gear.kind_id
            || offer.kind_contract_revision != gear.kind_contract_revision
            || offer.semantic_contract != gear.semantic_contract
        {
            return Err("residence checked gear differs from its actual known recipe".into());
        }
        software.push(offer);
    }
    if state_count != 1 || json_count != usize::from(reference.is_some()) {
        return Err("residence needs exactly one State and its selected publication only".into());
    }
    let mut catalog = conduit_workspace_make::catalog();
    for offer in &software {
        register(&mut catalog, offer)?;
    }
    // This explicit Host mode selects the known hosted recipes, then records
    // their exact declarations in canonical Host construction. Source grants no
    // hardware or directory custody; initialization independently acquires it.
    if configuration.capabilities.is_empty() {
        configuration.capabilities = software
            .iter()
            .map(|offer| conduit_host_make::CapabilityIntent {
                kind: offer.kind_id.as_str().into(),
                pinned_implementation: Some(offer.implementation.implementation_id.as_str().into()),
            })
            .collect();
    } else if configuration.capabilities.len() != software.len()
        || configuration.capabilities.iter().any(|intent| {
            !software.iter().any(|offer| {
                intent.kind == offer.kind_id.as_str()
                    && intent.pinned_implementation.as_deref()
                        == Some(offer.implementation.implementation_id.as_str())
            })
        })
    {
        return Err(
            "explicit residence implementations differ from its known selected recipes".into(),
        );
    }
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(configuration, &catalog, &packages).map_err(debug)?;
    let image = if let Some(image) = image {
        bounded_image(image)?;
        verify_configuration_image(&checked, image, &catalog)?;
        image.clone()
    } else {
        let (image, _) = build_default_host_image(
            checked.profile().clone(),
            &catalog,
            &packages,
            &BuildInputs {
                source_identity: source.expanded.checked_plot_id.as_str().into(),
                toolchain_available: true,
            },
        )
        .map_err(debug)?;
        bounded_image(&image)?;
        verify_configuration_image(&checked, &image, &catalog)?;
        image
    };
    Ok(Prepared {
        checked,
        source,
        software,
        catalog,
        image,
    })
}
