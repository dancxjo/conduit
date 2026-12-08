//! Exact installed projection/custody operations for reported original recording generations.
use conduit_core::{
    resource_requirement, semantic_digest, Back, BackOfferBuilder, CapabilityOffer,
    HostCallRequirement, FACE_RESOURCE_CLASS, RUNTIME_MEMORY_RESOURCE_CLASS,
};

pub const REPORTED_GENERATION_FACE_BASE: &str = "face/reported-generation-series";
pub const REPORTED_GENERATION_FACE_DRIVER: &str = "std/reported-generation-face@1";
pub const REPORTED_GENERATION_FACE_IMPLEMENTATION: &str = "std/reported-generation-series@1";
pub const REPORTED_GENERATION_PROJECT_CALL: &str = "conduit.host/reported-generation-project@1";
pub const REPORTED_GENERATION_CUSTODY_CALL: &str =
    "conduit.host/reported-generation-transfer-custody@1";

pub const REPORTED_GENERATION_PAIR_FACE_BASE: &str =
    conduit_semantic_catalog::REPORTED_GENERATION_PAIR_FACE_KIND;
pub const REPORTED_GENERATION_PAIR_FACE_DRIVER: &str = "std/reported-generation-pair-face@1";
pub const REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION: &str =
    "std/reported-generation-pair-series@1";
pub const REPORTED_GENERATION_PAIR_PROJECT_CALL: &str =
    "conduit.host/reported-generation-pair-project@1";
pub const REPORTED_GENERATION_PAIR_CUSTODY_CALL: &str =
    "conduit.host/reported-generation-pair-transfer-custody@1";

pub fn reported_generation_face_offer() -> Result<CapabilityOffer, String> {
    face_offer(
        conduit_semantic_catalog::reported_generation_face_kind()?,
        REPORTED_GENERATION_FACE_IMPLEMENTATION,
        "std/reported-generation-face-hosted@1",
        [
            REPORTED_GENERATION_PROJECT_CALL,
            REPORTED_GENERATION_CUSTODY_CALL,
        ],
        conduit_semantic_catalog::reported_generation_face_workspace_bytes()?,
    )
}

pub fn reported_generation_pair_face_offer() -> Result<CapabilityOffer, String> {
    face_offer(
        conduit_semantic_catalog::reported_generation_pair_face_kind()?,
        REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION,
        "std/reported-generation-pair-face-hosted@1",
        [
            REPORTED_GENERATION_PAIR_PROJECT_CALL,
            REPORTED_GENERATION_PAIR_CUSTODY_CALL,
        ],
        conduit_semantic_catalog::reported_generation_pair_face_workspace_bytes()?,
    )
}

fn face_offer(
    kind: conduit_core::Kind,
    implementation: &str,
    profile: &str,
    operations: [&'static str; 2],
    workspace: u32,
) -> Result<CapabilityOffer, String> {
    let maximum = kind.limits.max_queue_bytes;
    let operation = |contract: &'static str| HostCallRequirement {
        contract_id: contract.into(),
        target_kind: Some(kind.kind_id.clone()),
        maximum_in_flight: 1,
        maximum_input_bytes: maximum,
        maximum_output_bytes: 0,
    };
    let calls = operations.into_iter().map(operation).collect();
    let digest = semantic_digest(
        implementation,
        concat!(
            include_str!("reported_generation_face.rs"),
            include_str!("../../src/installed_std/reported_generation_factory.rs"),
            include_str!("../../src/installed_std/reported_generation_route.rs"),
            include_str!("../../src/installed_std/face_contribution_back.rs"),
            include_str!("../../src/installed_std/prepared_face_route.rs"),
            include_str!("../../src/installed_std/face_contribution_route.rs"),
            include_str!("../../src/installed_std/body_kernel/face_contributions.rs"),
            include_str!("../../src/body_execution/face_contribution.rs"),
            include_str!("../../src/body_execution/face_contribution/gate.rs"),
            include_str!("../../src/body_execution/face_contribution/retention.rs"),
            include_str!("../../src/image_initialization/reported_generation_face.rs"),
            include_str!("../../../../semantics/catalog/src/reported_generation_face.rs"),
            include_str!("../../../../semantics/face/src/quantity_observation_face.rs"),
            include_str!("../../../../semantics/face/src/quantity_observation_face/builder.rs"),
            include_str!("../../../../semantics/face/src/quantity_observation_face/model.rs"),
            include_str!("../../../../semantics/face/src/inspection_fragment_memory.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/lib.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/packed.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/recording.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/recording/reader.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/recording/history.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/recording_backing.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/reported_generation.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/reported_generation/wire.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/reported_generation/pair.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/reported_generation/schema.rs"),
            include_str!("../../../../mechanisms/devices/dht11/src/reported_generation/backing.rs"),
            include_str!("../../../../mechanisms/devices/dht11/build.rs"),
            include_str!("../../../../mechanisms/devices/dht11/build_recording.rs"),
            include_str!("../../../../mechanisms/devices/dht11/recording.conduit"),
            include_str!("../../../../plots/device-protocols/dht11.conduit"),
            include_str!("../../../../plots/device-protocols/pulse-types.conduit"),
        )
        .as_bytes(),
    );
    let artifact = format!(
        "sha256:{}",
        digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    Ok(BackOfferBuilder::new(
        kind,
        Back {
            capability_id: implementation.into(),
            implementation_id: implementation.into(),
            execution_profile_id: profile.into(),
            artifact_id: artifact.into(),
            host_calls: calls,
            resource_requirements: vec![
                resource_requirement(FACE_RESOURCE_CLASS, 1),
                resource_requirement(RUNTIME_MEMORY_RESOURCE_CLASS, workspace),
            ],
            authority_requirements: vec![],
        },
    )
    .build())
}
