//! Consuming offer construction preserves the admitted backing and contract.
use conduit_core::*;
#[path = "../../plot/tests/common/allocation_probe.rs"]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;

#[test]
fn consuming_builder_retains_large_defaults_without_allocating_another_owner() {
    let kind = Kind {
        kind_id: "fixture/prepared-program".into(),
        kind_contract_revision: "fixture/prepared-program@1".into(),
        startup_parameters: vec![FrontStartupParameter {
            name: "program".into(),
            value_type: ConfigurationValue::Text(String::new()).semantic_kind(),
            has_default: true,
        }],
        shorthand: None,
        inputs: vec![],
        outputs: vec![],
        configuration: vec![KindConfigurationField {
            key: "program".into(),
            rule: KindConfigurationRule::TextBytes { maximum: 64 * 1024 },
            default_value: ConfigurationValue::Text("x".repeat(64 * 1024)),
        }],
        semantic_laws: vec![],
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: 1,
        },
    };
    let expected = kind.semantic_contract();
    let builder = BackOfferBuilder::new(
        kind,
        Back {
            capability_id: "fixture/program".into(),
            execution_profile_id: "fixture/program@1".into(),
            implementation_id: "fixture/program@1".into(),
            artifact_id: "fixture/program@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    );
    let (offer, memory) = allocation_probe::observe(|| builder.build());
    assert_eq!(offer.semantic_contract, expected);
    assert_eq!((memory.allocation_attempts, memory.reallocations), (0, 0));
    offer.validate_constructed_semantic_contract().unwrap();
    let bytes = serde_json::to_vec(&offer).unwrap();
    let decoded: CapabilityOffer = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(decoded, offer);
}
