//! The installed resident Chat projection and custody boundary.
use conduit_core::{
    resource_requirement, semantic_digest, Back, BackOfferBuilder, CapabilityOffer,
    HostCallRequirement, FACE_RESOURCE_CLASS, RUNTIME_MEMORY_RESOURCE_CLASS,
};

pub const RESIDENT_CHAT_FACE_IMPLEMENTATION: &str = "std/resident-chat-face@2";
pub const RESIDENT_CHAT_PROJECT_CALL: &str = "conduit.host/resident-chat-project@1";
pub const RESIDENT_CHAT_CUSTODY_CALL: &str = "conduit.host/resident-chat-transfer-custody@1";
pub const RESIDENT_CHAT_DECODE_BYTES: usize = 512 * 1024;
pub const RESIDENT_CHAT_FRAGMENT_BYTES: usize =
    RESIDENT_CHAT_DECODE_BYTES + 3 * conduit_face::MAX_FACE_ID_BYTES;
pub const RESIDENT_CHAT_WORKSPACE_BYTES: usize =
    RESIDENT_CHAT_DECODE_BYTES + 4 * conduit_face::MAX_FACE_ID_BYTES;

pub fn resident_chat_face_offer() -> CapabilityOffer {
    let kind = conduit_chat::resident_chat_face_publication_contract();
    let calls = [RESIDENT_CHAT_PROJECT_CALL, RESIDENT_CHAT_CUSTODY_CALL].map(|contract| {
        HostCallRequirement {
            contract_id: contract.into(),
            target_kind: Some(kind.kind_id.clone()),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_chat::MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
            maximum_output_bytes: 0,
        }
    });
    let digest = semantic_digest(
        RESIDENT_CHAT_FACE_IMPLEMENTATION,
        concat!(
            include_str!("resident_chat_face.rs"),
            include_str!("../../src/installed_std/resident_chat_route.rs"),
            include_str!("../../src/installed_std/prepared_face_route.rs"),
            include_str!("../../src/installed_std/face_contribution_back.rs"),
            include_str!("../../../../semantics/chat/src/resident_face.rs"),
            include_str!("../../../../semantics/face/src/inspection_fragment_memory.rs"),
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
    BackOfferBuilder::new(
        kind,
        Back {
            capability_id: RESIDENT_CHAT_FACE_IMPLEMENTATION.into(),
            implementation_id: RESIDENT_CHAT_FACE_IMPLEMENTATION.into(),
            execution_profile_id: "std/resident-chat-face-hosted@1".into(),
            artifact_id: artifact.into(),
            host_calls: calls.into(),
            resource_requirements: vec![
                resource_requirement(FACE_RESOURCE_CLASS, 1),
                resource_requirement(
                    RUNTIME_MEMORY_RESOURCE_CLASS,
                    RESIDENT_CHAT_WORKSPACE_BYTES as u32,
                ),
            ],
            authority_requirements: vec![],
        },
    )
    .build()
}
