use super::*;
use conduit_core::{
    kind_id, BoundedResourceRef, ResourceExtent, ResourceLifetime, ResourceSemanticIdentity,
    ResourceVersionIdentity,
};
use conduit_kernel::{RequestId, ValueRef};

use crate::json_snapshot_file::snapshot_selection;

fn reference() -> BoundedResourceRef {
    BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([1; 32]),
        content_profile: kind_id(conduit_web::JSON_TEXT_INFO_ID),
        access_class: conduit_std_offers::JSON_SNAPSHOT_ACCESS_CLASS.into(),
        extent: ResourceExtent {
            bytes: 2,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([2; 32]),
            expires_at: None,
        },
    }
}

fn request(bytes: &[u8]) -> HostCallRequest {
    HostCallRequest {
        node: NodeId(2),
        request: RequestId(7),
        call: HostCallId(0),
        input: BoundedValueRef::new(
            ValueRef {
                slot: 0,
                generation: 1,
                byte_len: bytes.len() as u32,
            },
            4096,
        )
        .unwrap(),
    }
}

#[test]
fn real_read_survives_delivery_pressure_without_reopening_the_file() {
    let root = tempfile::tempdir().unwrap();
    let reference = reference();
    let (write, _) = snapshot_selection::binding("boot/write", true, reference.clone(), 256);
    let writer =
        snapshot_selection::selection(root.path(), "boot/write", true, reference.clone(), 256);
    let mut file = writer.prepare_operation(&write).unwrap();
    let encoded = file.publish(&write.authority[0], b"[]").unwrap().to_vec();
    let (read, _) = snapshot_selection::binding("boot/read", false, reference.clone(), 256);
    let reader = snapshot_selection::selection(root.path(), "boot/read", false, reference, 256);
    let mut host = JsonSnapshotHost {
        node: NodeId(2),
        write: false,
        authority: read.authority[0].clone(),
        recovery_digest: None,
        provider: reader.prepare_operation(&read).unwrap(),
        request: RequestState::Ready,
    };
    let original = request(&encoded);
    let mut wrong = original;
    wrong.call = HostCallId(1);
    assert!(host.execute(wrong, &encoded).is_err());

    let allocation = crate::allocation_probe::begin();
    let mut pending = host.execute(original, &encoded).unwrap();
    assert!(pending
        .deliver(original, |result| {
            assert_eq!(result.unwrap(), b"[]");
            Err(String::new())
        })
        .is_err());
    assert_eq!(allocation.finish_bytes(), 0);

    let mut paths = std::fs::read_dir(root.path()).unwrap();
    let exact_file = paths.next().unwrap().unwrap().path();
    assert!(paths.next().is_none());
    std::fs::remove_file(exact_file).unwrap();

    wrong = original;
    wrong.input.value.generation += 1;
    assert!(pending
        .deliver(wrong, |_| panic!("wrong request delivered"))
        .is_err());
    let allocation = crate::allocation_probe::begin();
    pending
        .deliver(original, |result| {
            assert_eq!(result.unwrap(), b"[]");
            Ok(())
        })
        .unwrap();
    assert_eq!(allocation.finish_bytes(), 0);
    assert!(pending
        .deliver(original, |_| panic!("retired request delivered"))
        .is_err());
    let mut next = original;
    next.request.0 += 1;
    assert!(host.execute(next, &encoded).is_err());
}

#[test]
fn publish_retains_the_exact_reference_and_never_repeats_the_file_effect() {
    let root = tempfile::tempdir().unwrap();
    let reference = reference();
    let encoded = reference.encode().unwrap();
    let (write, _) = snapshot_selection::binding("boot/write", true, reference.clone(), 256);
    let writer = snapshot_selection::selection(root.path(), "boot/write", true, reference, 256);
    let prepare = || JsonSnapshotHost {
        node: NodeId(2),
        write: true,
        authority: write.authority[0].clone(),
        recovery_digest: None,
        provider: writer.prepare_operation(&write).unwrap(),
        request: RequestState::Ready,
    };
    let original = request(b"[]");
    let mut invalid = prepare();
    let mut rejected = invalid.execute(original, b"[}").unwrap();
    rejected
        .deliver(original, |result| {
            assert!(matches!(
                result,
                Err(JsonSnapshotFileRefusal::InvalidJson(_))
            ));
            Ok(())
        })
        .unwrap();
    assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());

    let mut host = prepare();
    let allocation = crate::allocation_probe::begin();
    let mut pending = host.execute(original, b"[]").unwrap();
    assert!(pending
        .deliver(original, |result| {
            assert_eq!(result.unwrap(), encoded.as_slice());
            Err(String::new())
        })
        .is_err());
    assert_eq!(allocation.finish(), 0);
    let path = std::fs::read_dir(root.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut occupied = prepare();
    let mut refused = occupied.execute(original, b"{}").unwrap();
    refused
        .deliver(original, |result| {
            assert!(matches!(
                result,
                Err(JsonSnapshotFileRefusal::File(
                    conduit_linux_snapshot_store::FileSnapshotRefusal::PublishedNameExists
                ))
            ));
            Ok(())
        })
        .unwrap();
    std::fs::remove_file(path).unwrap();
    let mut foreign = original;
    foreign.request.0 += 1;
    assert!(pending
        .deliver(foreign, |_| panic!("foreign delivery"))
        .is_err());
    let allocation = crate::allocation_probe::begin();
    pending
        .deliver(original, |result| {
            assert_eq!(result.unwrap(), encoded.as_slice());
            Ok(())
        })
        .unwrap();
    assert_eq!(allocation.finish(), 0);
    assert!(host.execute(original, b"[]").is_err());
    assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());
}
