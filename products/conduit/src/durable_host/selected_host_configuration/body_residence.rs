//! Explicit Root-selected single-Source checkpoint equipment for one fresh Boot.
//! Selection is invoked only by the retained residence-workset mode, never by
//! merely seeing offers. Neither JSON nor reference bytes grant authority.
use conduit_core::*;
use conduit_host_make::{CheckedHostConfiguration, HostImage, MakeCatalog};
use conduit_plot::ExpandedAuthoringPlot;
use conduit_std_host::{
    body_execution::BodyExecutionResidence, json_snapshot_file::SelectedJsonSnapshotResidence,
    StdHost, StdHostConfig,
};
use conduit_std_offers::*;
use std::{
    fs::OpenOptions,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) struct ResidenceSelection {
    state_root: PathBuf,
    selected: Option<Arc<SelectedJsonSnapshotResidence>>,
    source: PlotIdentity,
    host: HostId,
    boot: BootId,
    input: Option<PortId>,
    output: PortId,
}
impl ResidenceSelection {
    pub(crate) fn matches_resident(&self, resident: &conduit_body::ResidentPlot) -> bool {
        self.source.source_document_id == resident.source_document_id
            && self.source.checked_plot_id == resident.checked_plot_id
    }
    pub(crate) fn state_root(&self) -> &Path {
        &self.state_root
    }
    pub(crate) fn json(&self) -> Option<&SelectedJsonSnapshotResidence> {
        self.selected.as_deref()
    }
    pub(crate) fn authority(&self) -> Option<&AuthorityGrant> {
        self.json().map(SelectedJsonSnapshotResidence::authority)
    }
    pub(crate) fn input_port(&self) -> Option<&PortId> {
        self.input.as_ref()
    }
    pub(crate) fn output_port(&self) -> &PortId {
        &self.output
    }
    pub(crate) fn output_capacity(&self) -> u16 {
        if self.input.is_some() {
            2
        } else {
            1
        }
    }
    pub(crate) fn execution(&self) -> BodyExecutionResidence<'_> {
        BodyExecutionResidence {
            state_root: self.state_root(),
            json_snapshot: self.json(),
            current_output_capacity: self.output_capacity(),
        }
    }
    pub(crate) fn matches_host(&self, host: &HostAdvertisement) -> bool {
        self.host == host.host_id && self.boot == host.boot_id
    }
    pub(crate) fn matches_source(&self, source: &ExpandedAuthoringPlot) -> bool {
        source.expanded.source_document_id == self.source.source_document_id
            && source.expanded.checked_plot_id == self.source.checked_plot_id
            && source.expanded.expanded_plot_id == self.source.expanded_plot_id
    }
}
/// Presence is a prerequisite check only; Root's explicit retained mode selects
/// this initializer. Other Hosts must not be redirected by this predicate.
pub(super) fn selected(checked: &CheckedHostConfiguration) -> bool {
    checked
        .configuration()
        .bases
        .iter()
        .any(|b| b.kind == BODY_STATE_DIRECTORY_BASE && b.initialization.is_some())
}
fn field<'a>(
    checked: &'a CheckedHostConfiguration,
    kind: &str,
    key: &str,
) -> Result<&'a str, String> {
    let mut bases = checked
        .configuration()
        .bases
        .iter()
        .filter(|b| b.kind == kind);
    let base = bases
        .next()
        .filter(|_| bases.next().is_none())
        .ok_or("residence Base absent or ambiguous")?;
    base.initialization
        .as_ref()
        .and_then(|i| i.values.get(key))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("residence {kind} requires explicit {key}"))
}
fn directory(path: &str) -> Result<std::fs::File, String> {
    if path.is_empty() || path.len() > 1024 || !Path::new(path).is_absolute() {
        return Err("residence requires an explicit absolute directory".into());
    }
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|e| format!("open selected residence directory: {e}"))
}
pub(super) fn reference(encoded: &str) -> Result<BoundedResourceRef, String> {
    if encoded.is_empty()
        || encoded.len() > MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES * 2
        || !encoded.len().is_multiple_of(2)
    {
        return Err("residence reference extent invalid".into());
    }
    let nibble = |b| match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        _ => Err("residence reference is not canonical lowercase hex"),
    };
    let bytes = encoded
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| Ok(nibble(p[0])? << 4 | nibble(p[1])?))
        .collect::<Result<Vec<_>, &str>>()?;
    let value =
        BoundedResourceRef::decode(&bytes).map_err(|e| format!("residence reference: {e:?}"))?;
    if value
        .encode()
        .map_err(|e| format!("residence reference: {e:?}"))?
        != bytes
    {
        return Err("residence reference differs from canonical encoding".into());
    }
    Ok(value)
}
fn ports(
    source: &ExpandedAuthoringPlot,
    publish: bool,
    recording: bool,
) -> Result<(Option<PortId>, PortId), String> {
    source
        .expanded
        .validate_expansion()
        .map_err(|e| format!("residence Source: {e:?}"))?;
    source
        .validate_boundary_provenance()
        .map_err(|e| format!("residence Fore: {e:?}"))?;
    if !source.expanded.activations.is_empty() || source.abnormal_export.is_some() {
        return Err("residence requires its exact finite local Source".into());
    }
    let mut states = source
        .expanded
        .gears
        .iter()
        .filter(|g| g.kind_id.as_str() == STATE_VALUE_KIND);
    let state = states
        .next()
        .filter(|_| states.next().is_none())
        .ok_or("residence needs one State")?;
    let [output] = source.output_bindings.as_slice() else {
        return Err("residence needs one Current Fore".into());
    };
    let ty = optional_info_type(
        StructuredInfoType::leaf(kind_id(RESOURCE_REFERENCE_INFO_ID))
            .map_err(|e| format!("reference Type: {e:?}"))?,
    )
    .map_err(|e| format!("optional Type: {e:?}"))?;
    let expected = ty
        .profile()
        .map_err(|e| format!("Current Type: {e:?}"))?
        .value_kind()
        .clone();
    let state_output = state
        .outputs
        .iter()
        .find(|p| p.port_id == output.gear_port_id)
        .ok_or("Current output absent")?;
    if output.gear_id != state.gear_id
        || output.track != ConnectionTrack::Payload
        || state_output.value_kind != expected
        || state_output.temporal != PortTemporal::Current
    {
        return Err("residence output is not exact optional-ResourceRef Current".into());
    }
    let input = if publish {
        let [input] = source.input_bindings.as_slice() else {
            return Err("publication requires exactly one typed input Fore".into());
        };
        let gear = source
            .expanded
            .gears
            .iter()
            .find(|g| g.gear_id == input.gear_id)
            .ok_or("JSON input gear absent")?;
        let port = gear
            .inputs
            .iter()
            .find(|p| p.port_id == input.gear_port_id)
            .ok_or("JSON input port absent")?;
        let (expected_kind, expected_value) = if recording {
            (
                conduit_semantic_catalog::ENVIRONMENT_RECORDING_PUBLISH_KIND,
                conduit_semantic_catalog::RECORDING_CHUNK_INFO_ID,
            )
        } else {
            (
                conduit_semantic_catalog::SNAPSHOT_PUBLISH_KIND,
                conduit_web::JSON_TEXT_INFO_ID,
            )
        };
        if gear.kind_id.as_str() != expected_kind
            || port.value_kind.as_str() != expected_value
            || port.temporal != PortTemporal::Value
            || input.track != ConnectionTrack::Payload
        {
            return Err("residence input is not the selected publication Fore".into());
        }
        Some(input.front_port_id.clone())
    } else {
        if !source.input_bindings.is_empty() || source.expanded.gears.len() != 1 {
            return Err("recovery requires the exact read-only State Source with no inputs".into());
        }
        None
    };
    Ok((input, output.front_port_id.clone()))
}
/// Caller supplies exact checked Source/software/catalog before this fresh Host
/// is advertised. Original grants arise solely from checked local operator intent
/// and actual acquired descriptor custody; producer payloads are not consulted.
#[allow(clippy::too_many_arguments)]
pub(super) fn initialize(
    config: StdHostConfig,
    image: &HostImage,
    catalog: &MakeCatalog,
    checked: &CheckedHostConfiguration,
    source: &ExpandedAuthoringPlot,
    software: &[CapabilityOffer],
) -> Result<(StdHost, Arc<ResidenceSelection>), String> {
    initialize_selected(config, image, catalog, checked, source, software, None)
}

#[allow(clippy::too_many_arguments)]
fn initialize_selected(
    config: StdHostConfig,
    image: &HostImage,
    catalog: &MakeCatalog,
    checked: &CheckedHostConfiguration,
    source: &ExpandedAuthoringPlot,
    software: &[CapabilityOffer],
    producer: Option<Arc<conduit_std_host::RecordingSelection>>,
) -> Result<(StdHost, Arc<ResidenceSelection>), String> {
    if !selected(checked) {
        return Err("explicit Body State residence Base absent".into());
    }
    let state_root = PathBuf::from(field(checked, BODY_STATE_DIRECTORY_BASE, "directory")?);
    // The selected Std initializer opens and retains State custody itself;
    // do not validate a different descriptor then imply it is that owner.
    let publish = checked
        .configuration()
        .bases
        .iter()
        .any(|b| b.kind == JSON_SNAPSHOT_BASE);
    let (input, output) = ports(source, publish, producer.is_some())?;
    let selected = if publish {
        if field(checked, JSON_SNAPSHOT_BASE, "operation")? != "publish"
            || field(checked, JSON_SNAPSHOT_BASE, "admission")? != "operator-admitted"
        {
            return Err("checkpoint requires explicit operator-admitted publication".into());
        }
        let reference = reference(field(checked, JSON_SNAPSHOT_BASE, "reference")?)?;
        let file = directory(field(checked, JSON_SNAPSHOT_BASE, "directory")?)?;
        let mut bases =
            image.manifest.base_selections.iter().filter(|b| {
                b.kind == JSON_SNAPSHOT_BASE && b.driver == JSON_SNAPSHOT_DIRECTORY_DRIVER
            });
        let base = bases
            .next()
            .filter(|_| bases.next().is_none())
            .ok_or("selected JSON IMAGE Base absent or ambiguous")?;
        let grant = AuthorityGrant {
            grant_id: format!("root/body-json/{}", config.boot_id.as_str()).into(),
            contract_id: JSON_SNAPSHOT_AUTHORITY.into(),
            host_call_contract_id: JSON_SNAPSHOT_PUBLISH_CALL.into(),
            subject_kind: if producer.is_some() {
                conduit_semantic_catalog::ENVIRONMENT_RECORDING_PUBLISH_KIND
            } else {
                conduit_semantic_catalog::SNAPSHOT_PUBLISH_KIND
            }
            .into(),
            host_id: config.host_id.clone(),
            boot_id: config.boot_id.clone(),
            capability_id: if producer.is_some() {
                "std/file-environment-recording-publish@1"
            } else {
                JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
            }
            .into(),
        };
        if grant.grant_id.as_str().len() > JSON_SNAPSHOT_MAXIMUM_ID_BYTES {
            return Err("current Boot cannot fit exact residence authority identity".into());
        }
        let local = ResourceReferenceBinding {
            identity: reference.identity,
            version: reference.lifetime.version,
            content_profile: reference.content_profile.clone(),
            access_class: JSON_SNAPSHOT_ACCESS_CLASS.into(),
            handle: format!("root/body-json-file/{}", config.boot_id.as_str()).into(),
            authority_contract: grant.contract_id.clone(),
            authority_grant: grant.grant_id.clone(),
            maximum_bytes: JSON_SNAPSHOT_MAXIMUM_BYTES.into(),
            maximum_items: Some(1),
            availability: ResourceReferenceAvailability::Available,
        };
        Some(Arc::new(
            SelectedJsonSnapshotResidence::prepare_for_base(
                file,
                reference,
                grant,
                local,
                HostBaseId::new(base.id.as_str()),
            )
            .map_err(|e| format!("prepare selected JSON residence: {e:?}"))?,
        ))
    } else {
        None
    };
    let host_id = config.host_id.clone();
    let boot_id = config.boot_id.clone();
    let host = if let Some(producer) = producer {
        StdHost::from_selected_recording_body_residence_image(
            config,
            image,
            catalog,
            checked,
            source,
            software,
            &state_root,
            selected.clone().ok_or("recording directory absent")?,
            producer,
        )?
    } else {
        StdHost::from_selected_body_residence_image(
            config,
            image,
            catalog,
            checked,
            source,
            software,
            &state_root,
            selected.clone(),
        )?
    };
    let custody = Arc::new(ResidenceSelection {
        state_root,
        selected,
        source: PlotIdentity {
            source_document_id: source.expanded.source_document_id.clone(),
            checked_plot_id: source.expanded.checked_plot_id.clone(),
            expanded_plot_id: source.expanded.expanded_plot_id.clone(),
        },
        host: host_id,
        boot: boot_id,
        input,
        output,
    });
    Ok((host, custody))
}

/// Constructs selection facts for authentication tests only. The test Host is
/// not initialized with this residence, so this cannot prove a Host Call.
#[cfg(test)]
pub(crate) fn authentication_fixture(
    host: &HostAdvertisement,
    source: &ExpandedAuthoringPlot,
    selected: SelectedJsonSnapshotResidence,
) -> Arc<ResidenceSelection> {
    Arc::new(ResidenceSelection {
        state_root: PathBuf::new(),
        selected: Some(Arc::new(selected)),
        source: PlotIdentity {
            source_document_id: source.expanded.source_document_id.clone(),
            checked_plot_id: source.expanded.checked_plot_id.clone(),
            expanded_plot_id: source.expanded.expanded_plot_id.clone(),
        },
        host: host.host_id.clone(),
        boot: host.boot_id.clone(),
        input: Some("fixture/input".into()),
        output: "fixture/current".into(),
    })
}

/// Prepare the actual selected Host and Source for product tests. Unlike the
/// authentication-only fixture, this opens and installs real local custody.
#[cfg(test)]
pub(crate) fn initialized_test_fixture(
    config: StdHostConfig,
    host_source: &str,
    workset_source: &str,
) -> Result<(StdHost, Arc<ResidenceSelection>, ExpandedAuthoringPlot), String> {
    let prepared = super::residence_workset::prepare(host_source, workset_source, None)?;
    let (host, selected) = initialize(
        config,
        &prepared.image,
        &prepared.catalog,
        &prepared.checked,
        &prepared.source,
        &prepared.software,
    )?;
    Ok((host, selected, prepared.source))
}

/// CPU fixture only: actual member/Line selection is not yet wired here.
#[cfg(test)]
pub(crate) fn initialized_recording_test_fixture(
    config: StdHostConfig,
    host_source: &str,
    workset_source: &str,
    producer: Arc<conduit_std_host::RecordingSelection>,
) -> Result<(StdHost, Arc<ResidenceSelection>, ExpandedAuthoringPlot), String> {
    let prepared =
        super::residence_workset::prepare_recording(host_source, workset_source, None, &producer)?;
    let (host, selected) = initialize_selected(
        config,
        &prepared.image,
        &prepared.catalog,
        &prepared.checked,
        &prepared.source,
        &prepared.software,
        Some(producer),
    )?;
    Ok((host, selected, prepared.source))
}
