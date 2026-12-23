use super::WorkerTextResult;
use conduit_core::*;
use conduit_std_host::hosted_resource::HostedResourceGeneration;
const LIMIT: u32 = 8192;

// Test delivery boundary only. The runtime still validates the entire result.
pub(super) fn publish(
    play: &ActivePlayIdentity,
    result: &WorkerTextResult,
    generation: u8,
) -> HostedResourceGeneration {
    let bytes = serde_json::to_vec(result).unwrap();
    assert!(bytes.len() <= LIMIT as usize);
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([1; 32]),
        content_profile: kind_id("test/worker-result@1"),
        access_class: ResourceClassId::from("resource/worker-result"),
        extent: ResourceExtent {
            bytes: bytes.len() as u64,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([generation; 32]),
            expires_at: None,
        },
    };
    let contract = ResourceContentRequirement {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        maximum_bytes: LIMIT,
        maximum_items: 1,
        retention: ResourceRetention::Play,
        sharing: ResourceSharing::SingleWriterPublished,
        access: ResourceAccessMode::WriteCandidatePublish,
        generation_slots: 1,
        reader_leases: 1,
        publication_slots: 1,
        sensitive: false,
    };
    let binding = ResourceBinding {
        pool_id: ResourcePoolId::from("pool/worker-result"),
        class_id: reference.access_class.clone(),
        units: 1,
        compute: None,
        protected: None,
        content: Some(ResourceContentOffer {
            contract,
            owner_host: play.host_id.clone(),
            owner_boot: play.boot_id.clone(),
            base_id: HostBaseId::from("base/arena"),
            residence_profile: kind_id("host/arena@1"),
        }),
    };
    let access = ResourceDereferenceRequirement {
        content_profile: reference.content_profile.clone(),
        access_class: reference.access_class.clone(),
        authority_contract: AuthorityContractId::from("authority/read-worker-result@1"),
        maximum_bytes: u64::from(LIMIT),
        maximum_items: Some(1),
    };
    let reference_binding = ResourceReferenceBinding {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        access_class: reference.access_class.clone(),
        handle: ResourceHandleId::from("opaque/local-worker-result"),
        authority_contract: access.authority_contract.clone(),
        authority_grant: reader(),
        maximum_bytes: u64::from(LIMIT),
        maximum_items: Some(1),
        availability: ResourceReferenceAvailability::Available,
    };
    let mut resource = HostedResourceGeneration::new(
        &binding,
        reference,
        access,
        reference_binding,
        Some(writer()),
    )
    .unwrap();
    resource.write_candidate(&writer(), &bytes).unwrap();
    resource.publish(&writer()).unwrap();
    resource
}
pub(super) fn reader() -> AuthorityGrantId {
    AuthorityGrantId::from("grant/worker-result-read")
}
pub(super) fn writer() -> AuthorityGrantId {
    AuthorityGrantId::from("grant/worker-result-publish")
}
