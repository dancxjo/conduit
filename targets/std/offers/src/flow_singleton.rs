use conduit_core::*;

pub const FLOW_SINGLETON_IMPLEMENTATION: &str = "std/kernel-flow-singleton@1";

pub fn flow_singleton_offer(
    value: &CheckedValueContract,
    schema: &StructuredInfoType,
) -> Result<CapabilityOffer, &'static str> {
    if value.maximum_bytes as usize > MAXIMUM_STRUCTURED_CANONICAL_BYTES {
        return Err("singleton value exceeds the finite canonical envelope");
    }
    let kind = conduit_semantic_catalog::flow_singleton_configured_contract(value, schema)?;
    Ok(BackOfferBuilder::new(
        kind,
        Back {
            capability_id: format!(
                "std/flow-singleton/{}/{}",
                value.value_kind.as_str(),
                value.maximum_bytes
            )
            .into(),
            execution_profile_id: "std/flow-singleton-kernel@1".into(),
            implementation_id: FLOW_SINGLETON_IMPLEMENTATION.into(),
            artifact_id: "conduit-composite/flow-singleton@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build())
}
