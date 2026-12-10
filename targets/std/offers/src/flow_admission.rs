//! Hosted realization of bounded Flow admission.
use conduit_core::{Back, BackOfferBuilder, CapabilityOffer, CheckedValueContract};

pub const FLOW_ADMISSION_IMPLEMENTATION: &str = "std/kernel-flow-admission@1";

pub fn flow_admission_offer(item: &CheckedValueContract) -> Result<CapabilityOffer, &'static str> {
    Ok(BackOfferBuilder::new(
        conduit_semantic_catalog::flow_admission_contract(item)?,
        Back {
            capability_id: format!(
                "std-flow-admission/{}/{}",
                item.value_kind.as_str(),
                item.maximum_bytes
            )
            .into(),
            execution_profile_id: "std/flow-admission-kernel@1".into(),
            implementation_id: FLOW_ADMISSION_IMPLEMENTATION.into(),
            artifact_id: "conduit-std-host/flow-admission@1".into(),
            host_calls: Vec::new(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build())
}
