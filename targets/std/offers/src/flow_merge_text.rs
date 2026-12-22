//! Exact hosted specialization of the finite merge for bounded text values.
use conduit_core::{
    kind_id, Back, BackOfferBuilder, CapabilityOffer, CheckedValueContract, StructuredInfoType,
};
pub const FLOW_MERGE_TEXT_IMPLEMENTATION: &str = "std/kernel-flow-merge-text@1";
pub const FLOW_MERGE_TEXT_MAXIMUM_BYTES: u32 = 256;

pub fn flow_merge_text_offer() -> CapabilityOffer {
    let kind = kind_id(conduit_text::TEXT_VALUE_KIND);
    let schema = StructuredInfoType::leaf(kind.clone()).expect("canonical Text leaf");
    let value = CheckedValueContract::new(kind, FLOW_MERGE_TEXT_MAXIMUM_BYTES, vec![])
        .expect("bounded Text merge contract");
    let contract = conduit_semantic_catalog::flow_merge_finite_semantic_contract(&value, &schema)
        .expect("finite merge admits Text");
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: "std/flow-merge-text/256@1".into(),
            execution_profile_id: "std/flow-merge-text-prepared@1".into(),
            implementation_id: FLOW_MERGE_TEXT_IMPLEMENTATION.into(),
            artifact_id: "conduit-composite/flow-merge-finite@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}
