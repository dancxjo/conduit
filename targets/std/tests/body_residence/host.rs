//! CPU selected IMAGE construction: caller-derived software contracts are added
//! before checking Make, never patched into a running advertisement or ledger.
use super::{residence, source::Compiled};
use conduit_core::*;
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs, ImplementationMetadata, MakeCatalog, PrerequisiteNode,
};
use conduit_std_host::{json_snapshot_file::SelectedJsonSnapshotResidence, StdHost, StdHostConfig};
use conduit_std_offers::*;
use std::{path::Path, sync::Arc};

pub fn initialize(
    compiled: &Compiled,
    root: &Path,
    boot: &str,
    selected: Option<Arc<SelectedJsonSnapshotResidence>>,
) -> Result<(StdHost, Option<Arc<SelectedJsonSnapshotResidence>>), String> {
    initialize_with_base(compiled, root, boot, selected, None)
}

pub fn initialize_with_base(
    compiled: &Compiled,
    root: &Path,
    boot: &str,
    selected: Option<Arc<SelectedJsonSnapshotResidence>>,
    replacement_base: Option<&str>,
) -> Result<(StdHost, Option<Arc<SelectedJsonSnapshotResidence>>), String> {
    initialize_with_options(
        compiled,
        root,
        boot,
        selected,
        replacement_base,
        None,
        || {},
        || {},
    )
}

/// Hooks surround only StdHost construction; all Make/catalog/selection inputs
/// and owned arguments are prepared first. `after` runs on success or refusal.
#[allow(clippy::too_many_arguments)]
pub fn initialize_with_options<F: FnOnce(), G: FnOnce()>(
    compiled: &Compiled,
    root: &Path,
    boot: &str,
    selected: Option<Arc<SelectedJsonSnapshotResidence>>,
    replacement_base: Option<&str>,
    heap_override: Option<u64>,
    before: F,
    after: G,
) -> Result<(StdHost, Option<Arc<SelectedJsonSnapshotResidence>>), String> {
    initialize_common(
        compiled,
        root,
        boot,
        selected,
        replacement_base,
        heap_override,
        None,
        before,
        after,
    )
}

#[allow(dead_code)] // Used by the separate recording IMAGE proof target.
pub fn initialize_recording(
    compiled: &Compiled,
    root: &Path,
    boot: &str,
    selected: Arc<SelectedJsonSnapshotResidence>,
    producer: Arc<conduit_std_host::RecordingSelection>,
) -> Result<(StdHost, Option<Arc<SelectedJsonSnapshotResidence>>), String> {
    initialize_common(
        compiled,
        root,
        boot,
        Some(selected),
        None,
        None,
        Some(producer),
        || {},
        || {},
    )
}

#[allow(clippy::too_many_arguments)]
fn initialize_common<F: FnOnce(), G: FnOnce()>(
    compiled: &Compiled,
    root: &Path,
    boot: &str,
    selected: Option<Arc<SelectedJsonSnapshotResidence>>,
    replacement_base: Option<&str>,
    heap_override: Option<u64>,
    producer: Option<Arc<conduit_std_host::RecordingSelection>>,
    before: F,
    after: G,
) -> Result<(StdHost, Option<Arc<SelectedJsonSnapshotResidence>>), String> {
    let mut software = vec![compiled.state_offer.clone()];
    software.extend(compiled.pure_offers.iter().cloned());
    if let Some(selection) = &selected {
        software.push(if let Some(producer) = &producer {
            producer.offer_for(content(selection), selection.reference())?
        } else {
            json_snapshot_offer(content(selection))?
        });
    }
    let mut catalog = conduit_workspace_make::catalog();
    for offer in &software {
        register(&mut catalog, offer);
    }
    let json_base = selected.as_ref().map(|selection| {
        let operation = if selection.authority().host_call_contract_id.as_str() == JSON_SNAPSHOT_PUBLISH_CALL { "publish" } else { "read" };
        let reference = selection.reference().encode().unwrap().iter().map(|b| format!("{b:02x}")).collect::<String>();
        format!("base = {{kind: \"{JSON_SNAPSHOT_BASE}\", implementation: \"{JSON_SNAPSHOT_DIRECTORY_DRIVER}\", initialization: {{preparation-pool: \"fixture/json-preparation\", directory: {}, reference: \"{reference}\", operation: \"{operation}\", admission: \"operator-admitted\"}}}}", serde_json::to_string(root.join("snapshots").to_str().unwrap()).unwrap())
    }).unwrap_or_default();
    let json_preparation = software
        .iter()
        .find(|offer| {
            offer.kind_id.as_str() == conduit_semantic_catalog::ENVIRONMENT_RECORDING_PUBLISH_KIND
        })
        .and_then(|offer| {
            offer
                .resource_requirements
                .iter()
                .find(|requirement| requirement.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS)
        })
        .map(|requirement| u64::from(requirement.units))
        .unwrap_or(u64::from(JSON_SNAPSHOT_PREPARATION_BYTES));
    let total_preparation = 64 * 1024 * 1024u64;
    let state_preparation = total_preparation
        - if selected.is_some() {
            json_preparation
        } else {
            0
        };
    let heap = heap_override.unwrap_or(134217728);
    let json_pool = if selected.is_some() {
        format!("need = {{id: \"fixture/json\", class: \"{JSON_SNAPSHOT_ACCESS_CLASS}\", slots: 1, bytes: 4096}}\n need = {{id: \"fixture/json-preparation\", class: \"conduit.resource/runtime-memory@1\", slots: {json_preparation}, bytes: {json_preparation}}}")
    } else {
        String::new()
    };
    let capabilities = software
        .iter()
        .map(|offer| {
            format!(
                "capability = {{kind: {}, pinned_implementation: {}}}",
                serde_json::to_string(offer.kind_id.as_str()).unwrap(),
                serde_json::to_string(offer.implementation.implementation_id.as_str()).unwrap()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let source = format!(
        r#"host body-residence-fixture {{
 schema = 1
 target = {{architecture: "x86_64", machine: "computer", os: "linux"}}
 base = {{kind: "timer/monotonic", implementation: "hosted/monotonic-clock@1"}}
 base = {{kind: "{BODY_STATE_DIRECTORY_BASE}", implementation: "{BODY_STATE_DIRECTORY_DRIVER}", initialization: {{preparation-pool: "fixture/state-preparation", directory: {state_root}}}}}
 {json_base}
 {capabilities}
 need = {{id: "fixture/state", class: "{STATE_VALUE_DURABLE_RESOURCE_CLASS}", slots: 1, bytes: 1024}}
 need = {{id: "fixture/state-preparation", class: "conduit.resource/runtime-memory@1", slots: {state_preparation}, bytes: {state_preparation}}}
 {json_pool}
 need = {{id: "fixture/timer", class: "conduit.resource/timer-slot@1", slots: 8, bytes: 512}}
 limits = {{static_memory_bytes: 16777216, heap_arena_bytes: {heap}, queue_items: 4096, buffered_bytes: 16777216, active_instances: 512, operation_slots: 256, timer_slots: 128, line_sessions: 64, evidence_items: 4096}}
}}"#,
        state_root = serde_json::to_string(root.join("state").to_str().unwrap()).unwrap()
    );
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).map_err(|e| format!("{e:?}"))?,
        &catalog,
        &packages,
    )
    .map_err(|e| format!("{e:?}"))?;
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/body-residence-selected-image".into(),
            toolchain_available: true,
        },
    )
    .map_err(|e| format!("{e:?}"))?;
    let selected = selected.map(|selection| {
        let base = image
            .manifest
            .base_selections
            .iter()
            .find(|base| base.kind == JSON_SNAPSHOT_BASE)
            .expect("checked JSON directory Base");
        Arc::new(
            SelectedJsonSnapshotResidence::prepare_for_base(
                std::fs::File::open(root.join("snapshots")).unwrap(),
                selection.reference().clone(),
                selection.authority().clone(),
                selection.local_reference().clone(),
                replacement_base.unwrap_or(&base.id).into(),
            )
            .expect("actual checked Base binding"),
        )
    });
    let retained = selected.clone();
    let config = StdHostConfig {
        host_id: residence::host_id(),
        boot_id: boot.into(),
        offer_generation: OfferGeneration(1),
    };
    let state_root = root.join("state");
    before();
    let host = if let Some(producer) = producer {
        StdHost::from_selected_recording_body_residence_image(
            config,
            &image,
            &catalog,
            &checked,
            &compiled.plot,
            &software,
            &state_root,
            selected.ok_or("recording directory absent")?,
            producer,
        )
    } else {
        StdHost::from_selected_body_residence_image(
            config,
            &image,
            &catalog,
            &checked,
            &compiled.plot,
            &software,
            &state_root,
            selected,
        )
    };
    after();
    Ok((host?, retained))
}

fn register(catalog: &mut MakeCatalog, offer: &CapabilityOffer) {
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
    catalog.implementations.insert(
        offer.implementation.implementation_id.as_str().into(),
        ImplementationMetadata {
            kind: offer.kind_id.as_str().into(),
            contract_revision: offer.kind_contract_revision.as_str().into(),
            targets: vec!["std/x86_64/computer".into()],
            prerequisites,
        },
    );
}

fn content(selection: &SelectedJsonSnapshotResidence) -> ResourceContentRequirement {
    let reference = selection.reference();
    ResourceContentRequirement {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        maximum_bytes: JSON_SNAPSHOT_MAXIMUM_BYTES,
        maximum_items: 1,
        retention: ResourceRetention::ExternalDurable,
        sharing: ResourceSharing::SingleWriterPublished,
        access: if selection.authority().host_call_contract_id.as_str()
            == JSON_SNAPSHOT_PUBLISH_CALL
        {
            ResourceAccessMode::WriteCandidatePublish
        } else {
            ResourceAccessMode::ReadPublished
        },
        generation_slots: 1,
        reader_leases: 1,
        publication_slots: u16::from(
            selection.authority().host_call_contract_id.as_str() == JSON_SNAPSHOT_PUBLISH_CALL,
        ),
        sensitive: true,
    }
}
