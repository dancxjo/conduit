//! CPU custody and preparation measurements for trusted firmware material.
use super::*;
use conduit_environment_runtime::appliance::{
    make_material::ApplianceMakeMaterial, preparation::PreparationRefusal,
};

#[path = "../../../../../targets/rp2040/proof/dht11/src/kernel_authority_policy.rs"]
#[allow(
    unexpected_cfgs,
    reason = "this CPU fixture selects the non-HTTP firmware policy"
)]
mod firmware_authority;
#[path = "../../../../../targets/rp2040/proof/dht11/src/appliance_native.rs"]
mod firmware_native;

fn material() -> (Vec<u8>, std::rc::Rc<std::cell::Cell<usize>>) {
    let source = compile(4, 3000).unwrap();
    let (ready, effects) = pulse::ready(0);
    let mut software = software(&source);
    let host = appliance_support::advertisement(&source, &mut software, &ready);
    let plan = source
        .plan_local(&host, &["conduit.base/local@1".into()], &[pulse::grant()])
        .unwrap();
    let material = ApplianceMakeMaterial::from_checked(&source, plan).unwrap();
    (serde_json::to_vec(&material).unwrap(), effects)
}

#[test]
fn compiled_material_prepares_the_existing_kernel_for_an_explicit_boot() {
    let (bytes, effects) = material();
    let (prepared, _allocation) = allocation_probe::observe(|| {
        let material: ApplianceMakeMaterial = serde_json::from_slice(&bytes).unwrap();
        // This test creates the exact build material itself. It models trusted
        // artifact custody; JSON decoding is not production authentication.
        unsafe { material.prepare_for_boot("fixture/material/fresh-boot".into()) }.unwrap()
    });
    assert!(c::verify_plan(&prepared.plan));
    assert_eq!((prepared.count, prepared.period_ms), (4, 3000));
    assert_eq!(
        prepared.plan.fragments[0].boot_id.as_str(),
        "fixture/material/fresh-boot"
    );
    assert!(prepared.plan.fragments[0]
        .placements
        .iter()
        .all(|g| g.boot_id.as_str() == "fixture/material/fresh-boot"));
    assert_eq!(prepared.prepared.kernel.drivers().len(), N);
    assert_eq!(
        prepared.prepared.kernel.values().reserved_storage_bytes(),
        conduit_environment_runtime::appliance::value_storage_bytes().unwrap()
    );
    assert_eq!(effects.get(), 0);
}

#[test]
fn material_cadence_and_metadata_corruption_refuse_without_native_effects() {
    let (bytes, effects) = material();
    for field in ["count", "period_ms"] {
        let mut document: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        document[field] = serde_json::json!(999);
        let material: ApplianceMakeMaterial = serde_json::from_value(document).unwrap();
        // Deliberately malformed trusted-fixture material must still refuse.
        assert!(matches!(
            unsafe { material.prepare_for_boot("fresh".into()) },
            Err(PreparationRefusal::Source)
        ));
    }
    let mut document: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    document["metadata"][1] = document["metadata"][0].clone();
    let material: ApplianceMakeMaterial = serde_json::from_value(document).unwrap();
    assert!(matches!(
        unsafe { material.prepare_for_boot("fresh".into()) },
        Err(PreparationRefusal::Source)
    ));
    assert_eq!(effects.get(), 0);
}

#[path = "../../../../../architecture/core/tests/common/sealed_state.rs"]
mod activation_fixture;

#[test]
fn valid_sealed_activation_material_is_not_silently_resealed_without_activations() {
    use c::*;
    let (bytes, _) = material();
    let mut document: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let original: Plan = serde_json::from_value(document["plan"].clone()).unwrap();
    let mut child = activation_fixture::fragment();
    child.host_id = original.fragments[0].host_id.clone();
    child.boot_id = original.fragments[0].boot_id.clone();
    for gear in &mut child.placements {
        gear.host_id = child.host_id.clone();
        gear.boot_id = child.boot_id.clone();
    }
    child.fore_ports = [
        ("in", "next", PortDirection::Input),
        ("out", "current", PortDirection::Output),
    ]
    .into_iter()
    .map(|(front, gear, direction)| PlannedForePort {
        front_port_id: front.into(),
        direction,
        placement_id: "placement".into(),
        gear_port_id: gear.into(),
        value_kind: "fixture/byte@1".into(),
        value_contract: None,
        abnormal_kind: None,
        track: ConnectionTrack::Payload,
        temporal: PortTemporal::Value,
        pressure_policy: DeliveryPressurePolicy::PreserveOrder,
        item_capacity: 1,
        byte_capacity: 1,
        selected_line: None,
    })
    .collect();
    let child = activation_fixture::seal(child);
    let activation = PlannedActivation {
        activation_id: "material/activation".into(),
        owner_placement_id: original.fragments[0].placements[0].placement_id.clone(),
        selected_plan_id: child.plan_id.clone(),
        selected_plan: Box::new(child),
        input: PlannedActivationFront {
            front_port_id: "in".into(),
            value_kind: "fixture/byte@1".into(),
            abnormal_kind: None,
        },
        output: PlannedActivationFront {
            front_port_id: "out".into(),
            value_kind: "fixture/byte@1".into(),
            abnormal_kind: None,
        },
        limits: PlannedActivationLimits {
            maximum_active: 1,
            maximum_queue_items: 1,
            maximum_queue_bytes: 1,
            maximum_items: 2,
        },
        terminal_policy: PlannedActivationTerminalPolicy::DrainThenPropagateExact,
        cancellation_policy:
            PlannedActivationCancellationPolicy::CancelActiveAndRejectLateCompletion,
        effect_multiplicity: PlannedActivationEffectMultiplicity::OncePerAcceptedInput,
        per_activation_sign_budget: SignStorageBudget {
            item_capacity: 2,
            byte_capacity: 64,
        },
    };
    let altered = seal_plan_with_activations(
        PlotIdentity {
            source_document_id: original.source_document_id,
            checked_plot_id: original.checked_plot_id,
            expanded_plot_id: original.expanded_plot_id,
        },
        original.completion_policy,
        original.realization_backs,
        vec![activation],
        original.fragments,
    );
    assert!(
        verify_plan(&altered),
        "the regression must pass ordinary sealing verification"
    );
    document["plan"] = serde_json::to_value(altered).unwrap();
    let material: ApplianceMakeMaterial = serde_json::from_value(document).unwrap();
    assert!(matches!(
        unsafe { material.prepare_for_boot("fresh".into()) },
        Err(PreparationRefusal::Source)
    ));
}

#[test]
fn consuming_material_retires_plan_before_software_and_kernel_preparation() {
    let (bytes, _) = material();
    let prototype: ApplianceMakeMaterial = serde_json::from_slice(&bytes).unwrap();
    // Pre-existing immutable frames model the caller's compiled-in flash input.
    // They are not part of the requested preparation heap measurement.
    let frames: Vec<_> = prototype
        .placements()
        .iter()
        .map(appliance_support::compact_frame)
        .collect();
    drop(prototype);
    allocation_sizes::start();
    let ((prepared, owner, effects), allocation) = allocation_probe::observe(|| {
        // Preserve the firmware caller's lifetime order: actual-shaped native
        // identity/provider first, then material decode and boxed staged layout.
        // Electrical ownership is replaced only by the named CPU transcript.
        let native = firmware_native::identity("pico-appliance/0123456789abcdef0123456789abcdef");
        let (ready, effects) = pulse::ready_with_identity(0, native.clone());
        let material: ApplianceMakeMaterial = serde_json::from_slice(&bytes).unwrap();
        // This CPU Root constructed and retained the exact immutable material.
        let staged = Box::new(unsafe { material.stage_for_boot(native.boot_id.clone()) }.unwrap());
        let plan = staged.plan();
        let fragment = &plan.fragments[0];
        let active = c::bind_active_play(&plan.plan_id, &fragment.host_id, &fragment.boot_id, 0);
        // The firmware issuance policy is reused with a deterministic CPU-only
        // issuer key; the actual transcript owner remains independently held.
        let (table, handle, claim) =
            firmware_authority::possession(&native, &plan.plan_id, &active, [7; 32]);
        let pulse = fragment
            .placements
            .iter()
            .find(|g| g.kind_id.as_str() == conduit_pulse_capture::PULSE_READ_KIND)
            .unwrap();
        let owner = ready
            .bind_selected(
                table,
                handle,
                claim,
                &conduit_pulse_capture::PulseReadContract::prepare().unwrap(),
                conduit_plan_lowering::selected_operation::SelectedOperationPlan {
                    fragment,
                    lowered: &staged.layout().lowered,
                    active: &active,
                    placement_id: &pulse.placement_id,
                },
            )
            .unwrap();
        let pulse_node = staged.layout().pulse_node;
        let consuming = (*staged).retire_plan();
        let prepared = consuming
            .prepare(|placement| {
                let (_, bytes) = frames
                    .iter()
                    .find(|(id, _)| id == placement)
                    .ok_or(PreparationRefusal::Source)?;
                serde_json::from_slice(bytes).map_err(|_| PreparationRefusal::Source)
            })
            .unwrap();
        assert_eq!(pulse_node, prepared.prepared.pulse_node);
        (prepared, owner, effects)
    });
    let sizes = allocation_sizes::finish();
    let events = allocation_sizes::take_events().unwrap();
    eprintln!(
        "appliance_consuming_peak_bytes={} live_bytes={} allocations={} reallocations={}",
        sizes.peak_bytes, sizes.live_bytes, allocation.allocations, allocation.reallocations
    );
    // Only the 32-bit CPU trace models the board's pointer/layout width.
    // This is allocator evidence, not a Cortex stack or physical-fit claim.
    #[cfg(target_pointer_width = "32")]
    {
        let replay = allocation_replay::replay(&events, 196 * 1024)
            .unwrap_or_else(|reason| panic!("appliance heap replay refused: {reason}"));
        eprintln!("appliance_allocator_replay={replay:?}");
    }
    #[cfg(not(target_pointer_width = "32"))]
    drop(events);
    assert_eq!(sizes.untracked_removed_bytes, 0);
    assert_eq!(sizes.peak_bytes, allocation.peak_bytes);
    assert_eq!((prepared.count, prepared.period_ms), (4, 3000));
    assert_eq!(effects.get(), 0);
    drop(owner);
}

#[test]
fn changed_streamed_frame_refuses_before_factory_allocation() {
    let (bytes, _) = material();
    let prototype: ApplianceMakeMaterial = serde_json::from_slice(&bytes).unwrap();
    let frames: Vec<_> = prototype
        .placements()
        .iter()
        .map(appliance_support::compact_frame)
        .collect();
    let material: ApplianceMakeMaterial = serde_json::from_slice(&bytes).unwrap();
    let staged = unsafe { material.stage_for_boot(pulse::identity().boot_id) }.unwrap();
    let (ready, effects) = pulse::ready(0);
    let (_owner, _) =
        pulse_budget::bind_budget(ready, staged.plan(), &staged.layout().lowered, 4).unwrap();
    let mut observation = None;
    let refused = staged.retire_plan().prepare(|placement| {
        let (_, bytes) = frames
            .iter()
            .find(|(id, _)| id == placement)
            .ok_or(PreparationRefusal::Source)?;
        let mut gear: c::PlannedGear = serde_json::from_slice(bytes).unwrap();
        gear.artifact_id = "foreign-artifact".into();
        observation = Some(allocation_probe::ObservationInterval::begin());
        Ok(gear)
    });
    let memory = observation.unwrap().finish();
    assert!(matches!(refused, Err(PreparationRefusal::Selection)));
    // One fixed Boot-identity rewrite is permitted. No factory or offer backing
    // may be allocated from an unpinned callback result.
    assert!(
        memory.allocation_attempts <= 1,
        "unexpected factory allocation: {memory:?}"
    );
    assert_eq!(effects.get(), 0);
}
