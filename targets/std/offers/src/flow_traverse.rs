//! Std offer for one finite collection traversal.
use conduit_core::*;

pub const FLOW_TRAVERSE_EXECUTION_PROFILE: &str = "conduit.std/flow-traverse-prepared@1";
pub const FLOW_TRAVERSE_IMPLEMENTATION: &str = "std/kernel-flow-traverse@1";
pub const FLOW_TRAVERSE_ARTIFACT: &str = "conduit-std-host/flow-traverse@1";

pub fn flow_traverse_offer(
    collection: &StructuredInfoType,
    input_maximum: u32,
    element: &CheckedValueContract,
) -> Result<CapabilityOffer, &'static str> {
    let kind = conduit_semantic_catalog::flow_traverse_semantic_contract(
        collection,
        input_maximum,
        element,
    )?;
    Ok(BackOfferBuilder::new(
        kind,
        Back {
            capability_id: CapabilityId::from(format!(
                "flow-traverse-{}-{input_maximum}-{}",
                collection
                    .profile()
                    .map_err(|_| "invalid collection profile")?
                    .value_kind()
                    .as_str(),
                element.maximum_bytes,
            )),
            execution_profile_id: ExecutionProfileId::from(FLOW_TRAVERSE_EXECUTION_PROFILE),
            implementation_id: ImplementationId::from(FLOW_TRAVERSE_IMPLEMENTATION),
            artifact_id: ArtifactId::from(FLOW_TRAVERSE_ARTIFACT),
            host_calls: Vec::new(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build())
}
