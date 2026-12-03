//! Full canonical sixteen-reference application catalogue and actual selections.
use super::*;
use conduit_core::*;
use std::{path::Path, sync::Arc};
pub fn chunk(seed: u8) -> BoundedResourceRef {
    BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([seed; 32]),
        content_profile: conduit_web::JSON_TEXT_INFO_ID.into(),
        access_class: "resource/snapshot@1".into(),
        extent: ResourceExtent {
            bytes: 1024,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([seed; 32]),
            expires_at: None,
        },
    }
}
pub fn json(first: u8) -> Vec<u8> {
    let refs = (first..first + 16).map(chunk).collect::<Vec<_>>();
    let catalog = catalogue::PreparedRecordingCatalog::prepare(&refs, 17, 32768).unwrap();
    assert_eq!(catalog.required_records(), 17);
    let mut reader = catalogue::PreparedRecordingCatalogReader::default();
    reader.read(catalog.content()).unwrap();
    assert_eq!(reader.len(), 16);
    for (i, r) in refs.iter().enumerate() {
        assert_eq!(
            reader.encoded_reference(i),
            Some(r.encode().unwrap().as_slice())
        );
    }
    conduit_web::validate_json_text(catalog.content().as_bytes()).unwrap();
    catalog.content().as_bytes().to_vec()
}
pub fn reference() -> BoundedResourceRef {
    let mut r = chunk(99);
    r.extent.bytes = json(1).len() as u64;
    r
}
pub fn directories() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("snapshots")).unwrap();
    std::fs::create_dir(root.path().join("state")).unwrap();
    root
}
pub fn prepare(
    root: &Path,
    boot: &str,
    previous: Option<conduit_body::Body>,
    sequence: u64,
    write: bool,
) -> (
    conduit_std_host::StdHost,
    Option<Arc<conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence>>,
    conduit_body::BodyPlanningSession,
    source::Compiled,
) {
    let selected = write.then(|| {
        Arc::new(residence::selected(
            &root.join("snapshots"),
            boot,
            reference(),
            false,
        ))
    });
    let compiled = source::compile(selected.as_ref().map(|s| s.reference()));
    let (host, selected) = host::initialize(&compiled, root, boot, selected).unwrap();
    let plan = body::plan(&compiled, host.advertisement(), selected.as_deref());
    let session = body::session(plan, previous, sequence, "catalogue-body");
    (host, selected, session, compiled)
}
pub fn input(bytes: Vec<u8>) -> conduit_std_host::ExternalForeInput {
    conduit_std_host::ExternalForeInput {
        front_port_id: "catalog".into(),
        track: ConnectionTrack::Payload,
        bytes,
    }
}
