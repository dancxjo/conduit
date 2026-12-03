//! Independently retained CPU Root selections around actual filesystem custody.
//! These explicit grants describe fixture admission, not producer authentication.
use conduit_core::*;
use conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence;
use std::{
    collections::BTreeMap,
    fs::File,
    path::{Path, PathBuf},
};
pub const JSON: &[u8] = br#"{"items":[1,2],"recorded":true}"#;
pub fn host_id() -> HostId {
    "host/body-residence-fixture".into()
}
pub fn reference(generation: u8) -> BoundedResourceRef {
    conduit_web::validate_json_text(JSON).unwrap();
    BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([61; 32]),
        content_profile: conduit_web::JSON_TEXT_INFO_ID.into(),
        access_class: conduit_std_offers::JSON_SNAPSHOT_ACCESS_CLASS.into(),
        extent: ResourceExtent {
            bytes: JSON.len() as u64,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([generation; 32]),
            expires_at: None,
        },
    }
}
pub fn selected(
    directory: &Path,
    boot: &str,
    reference: BoundedResourceRef,
    foreign: bool,
) -> SelectedJsonSnapshotResidence {
    selected_operation(directory, boot, reference, foreign, true)
}

pub fn selected_operation(
    directory: &Path,
    boot: &str,
    reference: BoundedResourceRef,
    foreign: bool,
    write: bool,
) -> SelectedJsonSnapshotResidence {
    let original = AuthorityGrant {
        grant_id: "fixture/body-residence/publish".into(),
        contract_id: conduit_std_offers::JSON_SNAPSHOT_AUTHORITY.into(),
        host_call_contract_id: if write {
            conduit_std_offers::JSON_SNAPSHOT_PUBLISH_CALL
        } else {
            conduit_std_offers::JSON_SNAPSHOT_READ_CALL
        }
        .into(),
        subject_kind: if write {
            conduit_semantic_catalog::SNAPSHOT_PUBLISH_KIND
        } else {
            conduit_semantic_catalog::SNAPSHOT_READ_KIND
        }
        .into(),
        host_id: if foreign {
            "host/foreign".into()
        } else {
            host_id()
        },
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
        handle: "fixture/body-residence/snapshot".into(),
        authority_contract: original.contract_id.clone(),
        authority_grant: original.grant_id.clone(),
        maximum_bytes: 4096,
        maximum_items: Some(1),
        availability: ResourceReferenceAvailability::Available,
    };
    SelectedJsonSnapshotResidence::prepare(
        File::open(directory).unwrap(),
        reference,
        original,
        local,
    )
    .unwrap()
}
pub fn images(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, images: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            let ty = entry.file_type().unwrap();
            assert!(
                !ty.is_symlink(),
                "owned fixture unexpectedly contains a symlink"
            );
            if ty.is_dir() {
                visit(root, &entry.path(), images);
            } else {
                images.insert(
                    entry.path().strip_prefix(root).unwrap().to_owned(),
                    std::fs::read(entry.path()).unwrap(),
                );
            }
        }
    }
    let mut output = BTreeMap::new();
    visit(root, root, &mut output);
    output
}
