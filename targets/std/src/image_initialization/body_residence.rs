//! Explicit Linux directory custody and checked software initialization on the
//! original IMAGE memory counter. No directory grant, disk reservation, producer
//! acknowledgement, encryption or power-loss guarantee is inferred.
use super::*;
use crate::{
    json_snapshot_file::SelectedJsonSnapshotResidence,
    kernel_preparation::{ImageMemoryLease, StagedImageMemory},
};
use conduit_host_make::CheckedHostConfiguration;
use conduit_plot::{
    ExpandedAuthoringPlot, PortableExpressionProgram, QualifiedExpressionProgramStorage,
};
use conduit_std_offers::*;
use std::{
    fs::{File, OpenOptions},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::Arc,
};
mod owned;
mod recipes;
use recipes::{canonical_reference_matches, entries, recipe_scratch, validate_recipe};

struct Witness {
    gear: GearId,
    offer: CapabilityOffer,
    configuration: Vec<ConfigurationEntry>,
}
/// Actual retained Root custody. The compact witnesses are checked once during
/// preparation; Plays compare the exact gear, contract and configuration.
pub(crate) struct InitialBodyResidence {
    pub(crate) entries: Vec<BaseProviderEntry>,
    pub(crate) capabilities: Vec<CapabilityOffer>,
    witnesses: Vec<Witness>,
    source: (SourceDocumentId, CheckedPlotId, ExpandedPlotId),
    selected: Option<Arc<SelectedJsonSnapshotResidence>>,
    root: File,
    canonical: PathBuf,
    execution: PathBuf,
    host: HostId,
    boot: BootId,
    _memory: ImageMemoryLease,
}
impl InitialBodyResidence {
    pub(crate) fn software_for(&self, placement: &PlannedGear) -> Option<&CapabilityOffer> {
        let witness = self
            .witnesses
            .iter()
            .find(|w| w.gear == placement.gear_id)?;
        (witness.offer.kind_id == placement.kind_id
            && witness.offer.kind_contract_revision == placement.kind_contract_revision
            && witness.offer.implementation.implementation_id == placement.implementation_id)
            .then_some(&witness.offer)
    }
    pub(crate) fn configuration_for(
        &self,
        placement: &PlannedGear,
    ) -> Option<&[ConfigurationEntry]> {
        self.software_for(placement)?;
        self.witnesses
            .iter()
            .find(|w| w.gear == placement.gear_id)
            .map(|w| w.configuration.as_slice())
    }
    pub(crate) fn validate_fragments(&self, fragments: &[&PlanFragment]) -> Result<(), String> {
        if fragments.len() != 1 {
            return Err("Body residence requires one exact checked Source fragment".into());
        }
        for fragment in fragments {
            if (
                &fragment.source_document_id,
                &fragment.checked_plot_id,
                &fragment.expanded_plot_id,
            ) != (&self.source.0, &self.source.1, &self.source.2)
                || fragment.placements.len() != self.witnesses.len()
                || fragment.placements.iter().any(|p| {
                    self.configuration_for(p)
                        .is_none_or(|configuration| configuration != p.configuration)
                })
            {
                return Err(
                    "Body residence fragment differs from initialized checked Source".into(),
                );
            }
        }
        Ok(())
    }
    pub(crate) fn state_execution_root(&self) -> &Path {
        &self.execution
    }
    pub(crate) fn validate_selection(
        &self,
        selection: &crate::BodyExecutionResidence<'_>,
        advertisement: &HostAdvertisement,
    ) -> Result<(), String> {
        if advertisement.host_id != self.host || advertisement.boot_id != self.boot {
            return Err("Body residence belongs to another Host or Boot".into());
        }
        let same = match (&self.selected, selection.json_snapshot) {
            (None, None) => true,
            (Some(held), Some(supplied)) => core::ptr::eq(held.as_ref(), supplied),
            _ => false,
        };
        if !same {
            return Err("Body JSON selection differs from initialized custody".into());
        }
        let canonical = std::fs::canonicalize(selection.state_root)
            .map_err(|_| "Body State root unavailable")?;
        let actual = std::fs::metadata(&canonical).map_err(|_| "Body State root unavailable")?;
        let held = self.root.metadata().map_err(|_| "Body State root lost")?;
        if canonical != self.canonical
            || !actual.is_dir()
            || actual.dev() != held.dev()
            || actual.ino() != held.ino()
        {
            return Err("Body State root differs from initialized directory".into());
        }
        if let Some(selected) = &self.selected {
            validate_current(selected, &self.host, &self.boot)?;
        }
        Ok(())
    }
}
impl StdHost {
    /// Initialize only exact checked State/Some(Ref)/JSON recipes with explicit
    /// caller-retained directory custody. Software offers are caller/catalog
    /// inputs, not ambient type specializations or runtime authority.
    #[allow(clippy::too_many_arguments)]
    pub fn from_selected_body_residence_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        source: &ExpandedAuthoringPlot,
        software: &[CapabilityOffer],
        state_root: &Path,
        selected: Option<Arc<SelectedJsonSnapshotResidence>>,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let (owner, memory) = prepare(
            &config, image, catalog, checked, source, software, state_root, selected,
        )?;
        Self::from_selected_initial_bases(
            config.clone(),
            image,
            catalog,
            InitialBases {
                body_residence: Some(Arc::new(owner)),
                memory: Some(memory),
                ..InitialBases::default()
            },
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn prepare<'a>(
    config: &'a StdHostConfig,
    image: &'a HostImage,
    catalog: &MakeCatalog,
    checked: &CheckedHostConfiguration,
    source: &ExpandedAuthoringPlot,
    software: &[CapabilityOffer],
    state_root: &Path,
    selected: Option<Arc<SelectedJsonSnapshotResidence>>,
) -> Result<(InitialBodyResidence, StagedImageMemory<'a>), String> {
    let memory = StagedImageMemory::verified(config, image, checked, catalog)?;
    if source.expanded.gears.is_empty()
        || source.expanded.gears.len() > 3
        || software.is_empty()
        || software.len() > 3
    {
        return Err("Body residence requires one finite checked software workset".into());
    }
    recipes::preflight_catalog(catalog, software)?;
    let state = exact_base(
        image,
        BODY_STATE_DIRECTORY_BASE,
        BODY_STATE_DIRECTORY_DRIVER,
    )?;
    let directory = parameter(checked, BODY_STATE_DIRECTORY_BASE, "directory")?;
    if directory.is_empty()
        || directory.len() > 1024
        || !Path::new(directory).is_absolute()
        || state_root != Path::new(directory)
    {
        return Err("Body State requires its exact explicit absolute directory".into());
    }
    let json_base = image
        .manifest
        .base_selections
        .iter()
        .find(|b| b.kind == JSON_SNAPSHOT_BASE);
    if json_base.is_some() != selected.is_some() {
        return Err("Body JSON requires actual selected directory custody".into());
    }
    if let Some(selection) = &selected {
        let base = exact_base(image, JSON_SNAPSHOT_BASE, JSON_SNAPSHOT_DIRECTORY_DRIVER)?;
        validate_current(selection, &config.host_id, &config.boot_id)?;
        if selection.base_id().as_str() != base.id {
            return Err("Body JSON selection differs from resolved IMAGE Base".into());
        }
        let directory = parameter(checked, JSON_SNAPSHOT_BASE, "directory")?;
        if directory.is_empty() || directory.len() > 1024 || !Path::new(directory).is_absolute() {
            return Err("Body JSON directory must be explicit and absolute".into());
        }
        let _path_memory =
            memory.reserve(libc::PATH_MAX as usize + ImageMemoryLease::owned_backing_bytes())?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(directory)
            .map_err(|_| "Body JSON directory unavailable")?;
        if !selection
            .directory()
            .matches_directory(&file)
            .map_err(|_| "Body JSON directory unavailable")?
        {
            return Err("Body JSON directory differs from selected custody".into());
        }
        let _reference_memory = memory.reserve(
            MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES + ImageMemoryLease::owned_backing_bytes(),
        )?;
        let reference = parameter(checked, JSON_SNAPSHOT_BASE, "reference")?;
        if reference.is_empty()
            || reference.len() > 1024
            || !canonical_reference_matches(reference, selection.reference())
        {
            return Err("Body JSON reference differs from selected original generation".into());
        }
        let operation = parameter(checked, JSON_SNAPSHOT_BASE, "operation")?;
        let expected =
            if selection.authority().host_call_contract_id.as_str() == JSON_SNAPSHOT_PUBLISH_CALL {
                "publish"
            } else {
                "read"
            };
        if operation != expected
            || parameter(checked, JSON_SNAPSHOT_BASE, "admission")? != "operator-admitted"
        {
            return Err("Body JSON operation lacks explicit checked admission".into());
        }
    }
    // Census the exact fixed-shape offer/configuration owners before any clone.
    // Recipe construction scratch is reserved independently below.
    let mut bytes = core::mem::size_of::<InitialBodyResidence>()
        + ImageMemoryLease::owned_backing_bytes()
        + 2 * core::mem::size_of::<usize>();
    bytes = bytes
        .checked_add(source.expanded.gears.len() * core::mem::size_of::<Witness>())
        .ok_or("Body witness overflow")?;
    for offer in software {
        bytes = bytes
            .checked_add(
                owned::offer(offer)
                    .ok_or("unsupported Body software metadata")?
                    .checked_mul(2)
                    .ok_or("Body offer overflow")?,
            )
            .ok_or("Body offer overflow")?;
    }
    for gear in &source.expanded.gears {
        bytes = bytes
            .checked_add(gear.gear_id.0.len())
            .and_then(|n| n.checked_add(owned::configuration(&gear.configuration)?))
            .ok_or("unsupported Body configuration owners")?;
    }
    bytes = bytes
        .checked_add(
            directory.len() * 2
                + "/proc/self/fd/".len()
                + 20
                + config.host_id.0.len()
                + config.boot_id.0.len(),
        )
        .ok_or("Body directory overflow")?;
    // Additional recipe scratch and Base/Resource envelope ownership are filled
    // by the reviewed receipt helpers before the first constructor allocation.
    let envelopes = owned::base_envelopes(config, image, selected.as_deref())?;
    let scratch = recipe_scratch(source, software)?
        .checked_add(owned::projection_owners(
            config,
            image,
            software,
            selected.as_deref(),
        )?)
        .and_then(|n| n.checked_add(envelopes))
        .ok_or("Body Base preparation overflow")?;
    bytes = bytes
        .checked_add(scratch)
        .ok_or("Body initialization overflow")?;
    bytes = bytes
        .checked_add(source.expanded.source_document_id.0.len())
        .and_then(|n| n.checked_add(source.expanded.checked_plot_id.0.len()))
        .and_then(|n| n.checked_add(source.expanded.expanded_plot_id.0.len()))
        .ok_or("Body Source identity overflow")?;
    let lease = memory.reserve(bytes)?;
    let root = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(state_root)
        .map_err(|_| "Body State directory unavailable")?;
    root.sync_all()
        .map_err(|_| "Body State directory cannot synchronize")?;
    let canonical =
        std::fs::canonicalize(state_root).map_err(|_| "Body State directory unavailable")?;
    let mut execution = String::with_capacity("/proc/self/fd/".len() + 20);
    use std::fmt::Write as _;
    write!(&mut execution, "/proc/self/fd/{}", root.as_raw_fd())
        .map_err(|_| "Body execution path overflow")?;
    let execution = PathBuf::from(execution);
    if canonical.as_os_str().len() > 1024 {
        return Err("canonical Body State root exceeds 1024 bytes".into());
    }
    let mut witnesses = Vec::with_capacity(source.expanded.gears.len());
    for gear in &source.expanded.gears {
        let mut offers = software
            .iter()
            .filter(|offer| offer.kind_id == gear.kind_id);
        let offer = offers
            .next()
            .filter(|_| offers.next().is_none())
            .ok_or("Body software specialization is absent or ambiguous")?;
        validate_recipe(gear, offer, selected.as_deref())?;
        witnesses.push(Witness {
            gear: gear.gear_id.clone(),
            offer: offer.clone(),
            configuration: gear.configuration.clone(),
        });
    }
    if software
        .iter()
        .any(|offer| !witnesses.iter().any(|w| w.offer == *offer))
    {
        return Err("Body supplied software is not invoked by checked Source".into());
    }
    let (entries, capabilities) =
        entries(config, image, checked, state, software, selected.as_deref())?;
    Ok((
        InitialBodyResidence {
            entries,
            capabilities,
            witnesses,
            source: (
                source.expanded.source_document_id.clone(),
                source.expanded.checked_plot_id.clone(),
                source.expanded.expanded_plot_id.clone(),
            ),
            selected,
            root,
            canonical,
            execution,
            host: config.host_id.clone(),
            boot: config.boot_id.clone(),
            _memory: lease,
        },
        memory,
    ))
}
fn exact_base<'a>(
    image: &'a HostImage,
    kind: &str,
    driver: &str,
) -> Result<&'a conduit_host_make::BaseSelection, String> {
    let mut bases = image
        .manifest
        .base_selections
        .iter()
        .filter(|b| b.kind == kind);
    bases
        .next()
        .filter(|b| b.driver == driver)
        .filter(|_| bases.next().is_none())
        .ok_or_else(|| format!("Body residence requires one exact {kind} Base"))
}
fn parameter<'a>(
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
        .ok_or("Body directory declaration absent or ambiguous")?;
    let fields = &base
        .initialization
        .as_ref()
        .ok_or("Body directory initialization absent")?
        .values;
    let required = if kind == JSON_SNAPSHOT_BASE {
        &[
            "directory",
            "reference",
            "operation",
            "admission",
            "preparation-pool",
        ][..]
    } else {
        &["directory", "preparation-pool"][..]
    };
    if fields.len() != required.len() || required.iter().any(|key| !fields.contains_key(*key)) {
        return Err("Body directory initialization fields differ from its exact contract".into());
    }
    fields
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("Body directory field {key} must be explicit text"))
}
fn validate_current(
    selected: &SelectedJsonSnapshotResidence,
    host: &HostId,
    boot: &BootId,
) -> Result<(), String> {
    let r = selected.reference();
    r.validate()
        .map_err(|_| "Body JSON original reference is invalid")?;
    let grant = selected.authority();
    let local = selected.local_reference();
    let write = match grant.host_call_contract_id.as_str() {
        JSON_SNAPSHOT_PUBLISH_CALL => true,
        JSON_SNAPSHOT_READ_CALL => false,
        _ => return Err("Body JSON operation is unsupported".into()),
    };
    let implementation = if write {
        JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
    } else {
        JSON_SNAPSHOT_READ_IMPLEMENTATION
    };
    let kind = if write {
        conduit_semantic_catalog::SNAPSHOT_PUBLISH_KIND
    } else {
        conduit_semantic_catalog::SNAPSHOT_READ_KIND
    };
    if grant.host_id != *host
        || grant.boot_id != *boot
        || grant.contract_id.as_str() != JSON_SNAPSHOT_AUTHORITY
        || grant.capability_id.as_str() != implementation
        || grant.subject_kind.as_str() != kind
        || local.identity != r.identity
        || local.version != r.lifetime.version
        || local.content_profile != r.content_profile
        || local.access_class != r.access_class
        || local.authority_contract != grant.contract_id
        || local.authority_grant != grant.grant_id
        || local.maximum_bytes != 4096
        || local.maximum_items != Some(1)
        || local.availability != ResourceReferenceAvailability::Available
    {
        return Err("Body JSON current original authority/local binding differs".into());
    }
    if r.content_profile.as_str() != conduit_web::JSON_TEXT_INFO_ID
        || r.access_class.as_str() != JSON_SNAPSHOT_ACCESS_CLASS
        || !(1..=4096).contains(&r.extent.bytes)
        || r.extent.items != Some(1)
        || r.lifetime.expires_at.is_some()
    {
        return Err("Body JSON exact original generation profile differs".into());
    }
    for text in [
        grant.grant_id.as_str(),
        grant.contract_id.as_str(),
        grant.host_call_contract_id.as_str(),
        grant.subject_kind.as_str(),
        grant.host_id.as_str(),
        grant.boot_id.as_str(),
        grant.capability_id.as_str(),
        local.handle.as_str(),
        local.content_profile.as_str(),
        local.access_class.as_str(),
        local.authority_contract.as_str(),
        local.authority_grant.as_str(),
    ] {
        if text.is_empty() || text.len() > JSON_SNAPSHOT_MAXIMUM_ID_BYTES {
            return Err("Body JSON selected metadata exceeds finite profile".into());
        }
    }
    Ok(())
}
