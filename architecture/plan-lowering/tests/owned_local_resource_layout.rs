//! Plain local resource custody tables use the same funded materializer.
use conduit_core::*;
use conduit_plan_lowering::{
    fragment_set::{
        lower_local_fragment_set_from_plans_with_limit, lower_local_fragment_set_layout_from_plans,
        lowered_local_fragment_set_backing_bytes, FragmentSetBounds,
    },
    lowering::{fragment_lowering_layout, LoweringError, FIXED_KERNEL_STORAGE_PROFILE},
};
#[path = "../../plot/tests/common/allocation_probe.rs"]
mod allocation_probe;
#[path = "../../core/tests/common/sealed_state.rs"]
mod common;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;
fn bounds() -> FragmentSetBounds {
    FragmentSetBounds {
        fragments: 1,
        nodes: 8,
        cords: 8,
        queue_slots: 16,
        value_bytes: 4096,
        sign_items: 128,
        sign_bytes: 8192,
    }
}
fn plan() -> Plan {
    let mut fragment = common::fragment();
    fragment.states.clear();
    let binding = ResourceBinding {
        pool_id: "local/pool".into(),
        class_id: "local/resource".into(),
        units: 1,
        protected: None,
        compute: None,
        content: None,
    };
    let contract = ResourcePortContract {
        port_id: "current".into(),
        class_id: binding.class_id.clone(),
        ownership: ResourcePortOwnership::Move,
        lifecycle: ResourcePortLifecycle::Play,
        mobility: ResourcePortMobility::HostLocal,
    };
    let mut sink = fragment.placements[0].clone();
    sink.placement_id = "sink".into();
    sink.gear_id = "sink".into();
    sink.outputs.clear();
    let mut input = contract.clone();
    input.port_id = "next".into();
    sink.semantic_contract.laws = vec![KindSemanticLaw::ResourcePorts(vec![input])];
    let source = &mut fragment.placements[0];
    source.inputs.clear();
    source.resources.push(binding.clone());
    source.semantic_contract.laws = vec![KindSemanticLaw::ResourcePorts(vec![contract.clone()])];
    fragment.placements.push(sink);
    fragment.startup_order.push("sink".into());
    fragment.connections.push(PlannedConnection {
        connection_id: "local/cord".into(),
        source_placement_id: "placement".into(),
        source_port_id: "current".into(),
        sink_placement_id: "sink".into(),
        sink_port_id: "next".into(),
        value_kind: "fixture/byte@1".into(),
        resource: Some(PlannedResourceConnection {
            contract,
            owner_placement_id: "placement".into(),
            source_binding: binding,
        }),
        abnormal_kind: None,
        track: ConnectionTrack::Payload,
        temporal: PortTemporal::Value,
        pressure_policy: DeliveryPressurePolicy::PreserveOrder,
        selected_line: None,
        admitted_lines: vec![],
        item_capacity: 1,
        byte_capacity: 1,
    });
    fragment.sign_storage_budget =
        mandatory_sign_storage_requirement(&fragment.expected_sign).unwrap();
    common::seal(fragment)
}
#[test]
fn local_resource_inventory_covers_actual_peak_and_retained_capacity() {
    let plan = plan();
    assert!(verify_plan(&plan));
    let (layout, census) = allocation_probe::observe(|| {
        lower_local_fragment_set_layout_from_plans(&[&plan], FIXED_KERNEL_STORAGE_PROFILE, bounds())
    });
    let layout = layout.unwrap();
    assert_eq!((census.allocations, census.reallocations), (0, 0));
    let (refused, short) = allocation_probe::observe(|| {
        lower_local_fragment_set_from_plans_with_limit(
            &[&plan],
            FIXED_KERNEL_STORAGE_PROFILE,
            bounds(),
            layout.peak_owned_bytes - 1,
        )
    });
    assert!(refused.is_err());
    assert_eq!((short.allocations, short.reallocations), (0, 0));
    let (lowered, observed) = allocation_probe::observe(|| {
        lower_local_fragment_set_from_plans_with_limit(
            &[&plan],
            FIXED_KERNEL_STORAGE_PROFILE,
            bounds(),
            layout.peak_owned_bytes,
        )
    });
    let lowered = lowered.unwrap();
    assert!(
        observed.peak_bytes <= layout.peak_owned_bytes,
        "{observed:?} {layout:?}"
    );
    assert!(
        lowered_local_fragment_set_backing_bytes(&lowered).unwrap() <= layout.retained_owned_bytes
    );
    assert_eq!(lowered.partitions[0].resource_cords.len(), 1);
    assert_eq!(lowered.partitions[0].identity.resource_connections.len(), 1);
}
#[test]
fn transferred_resource_authority_still_has_no_local_receipt() {
    let mut plan = plan();
    plan.fragments[0].connections[0]
        .resource
        .as_mut()
        .unwrap()
        .contract
        .mobility = ResourcePortMobility::AdmittedTransfer;
    let (result, observed) =
        allocation_probe::observe(|| fragment_lowering_layout(&plan.fragments[0]));
    assert_eq!(result, Err(LoweringError::UnsupportedOwnedLayout));
    assert_eq!((observed.allocations, observed.reallocations), (0, 0));
}
