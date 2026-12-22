//! Trusted fixture selects an original grant independently of the planned operation.
use super::SelectedJsonSnapshotResidence;
use conduit_core::*;
use std::fs::File;

pub(super) fn binding(
    boot: &str,
    write: bool,
    reference: BoundedResourceRef,
    maximum_bytes: u32,
) -> (PlannedGear, BoundedResourceRef) {
    let content = ResourceContentRequirement {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        maximum_bytes,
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
        sensitive: false,
    };
    let offer = conduit_std_offers::json_snapshot_offer(content.clone()).unwrap();
    let host: HostId = "notebook-storage".into();
    let boot: BootId = boot.into();
    let authority = AuthorityBinding {
        grant_id: format!(
            "grant/{}/{}",
            boot.as_str(),
            if write { "save" } else { "load" }
        )
        .into(),
        contract_id: conduit_std_offers::JSON_SNAPSHOT_AUTHORITY.into(),
        host_call_contract_id: offer.host_calls[0].contract_id.clone(),
        subject_kind: offer.kind_id.clone(),
        host_id: host.clone(),
        boot_id: boot.clone(),
        capability_id: offer.capability_id.clone(),
    };
    let resource = ResourceBinding {
        pool_id: "notebook-selected-root".into(),
        class_id: reference.access_class.clone(),
        units: 1,
        protected: None,
        compute: None,
        content: Some(ResourceContentOffer {
            contract: content,
            owner_host: host.clone(),
            owner_boot: boot.clone(),
            base_id: conduit_std_offers::JSON_SNAPSHOT_BASE.into(),
            residence_profile: kind_id(conduit_std_offers::JSON_SNAPSHOT_RESIDENCE),
        }),
    };
    (
        planned_gear_from_parts! {
            semantic_contract: offer.semantic_contract,
            placement_id: "publication".into(), gear_id: "publication".into(),
            kind_id: offer.kind_id, kind_contract_revision: offer.kind_contract_revision,
            execution_profile_id: offer.implementation.execution_profile_id,
            configuration: vec![ConfigurationEntry {key: "reference".into(), value: ConfigurationValue::Text(super::hex(&reference.encode().unwrap()))}], host_id: host, boot_id: boot, offer_generation: OfferGeneration(1),
            capability_id: offer.capability_id, implementation_id: offer.implementation.implementation_id,
            artifact_id: offer.implementation.artifact_id, base: None,
            realization_characteristics: vec![], limits: offer.limits,
            inputs: offer.inputs, outputs: offer.outputs, terminal_transductions: vec![],
            host_calls: offer.host_calls, resources: vec![resource, ResourceBinding {pool_id: "json/preparation".into(), class_id: RUNTIME_MEMORY_RESOURCE_CLASS.into(), units: conduit_std_offers::JSON_SNAPSHOT_PREPARATION_BYTES, protected: None,compute:None,content:None}], authority: vec![authority], pool_references: vec![],
        },
        reference,
    )
}

pub(super) fn selection(
    root: &std::path::Path,
    boot: &str,
    write: bool,
    reference: BoundedResourceRef,
    maximum_bytes: u32,
) -> SelectedJsonSnapshotResidence {
    let original = AuthorityGrant {
        grant_id: format!("grant/{boot}/{}", if write { "save" } else { "load" }).into(),
        contract_id: conduit_std_offers::JSON_SNAPSHOT_AUTHORITY.into(),
        host_call_contract_id: if write {
            conduit_std_offers::JSON_SNAPSHOT_PUBLISH_CALL
        } else {
            conduit_std_offers::JSON_SNAPSHOT_READ_CALL
        }
        .into(),
        subject_kind: if write {
            "resource/publish-json-snapshot"
        } else {
            "resource/read-json-snapshot"
        }
        .into(),
        host_id: "notebook-storage".into(),
        boot_id: boot.into(),
        capability_id: if write {
            conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
        } else {
            conduit_std_offers::JSON_SNAPSHOT_READ_IMPLEMENTATION
        }
        .into(),
    };
    let local = ResourceReferenceBinding {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        access_class: reference.access_class.clone(),
        handle: "fixture/actual-directory".into(),
        authority_contract: original.contract_id.clone(),
        authority_grant: original.grant_id.clone(),
        maximum_bytes: maximum_bytes.into(),
        maximum_items: Some(1),
        availability: ResourceReferenceAvailability::Available,
    };
    SelectedJsonSnapshotResidence::prepare(File::open(root).unwrap(), reference, original, local)
        .unwrap()
}
