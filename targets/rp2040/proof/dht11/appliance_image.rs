//! Build-side application policy; no native readiness or authority is installed.
use conduit_core as c;
use conduit_environment_runtime::{
    appliance::{make_material::ApplianceMakeMaterial, software::compile_offer_templates},
    construction,
};
use conduit_pulse_capture::{installation::*, *};
use std::{fs, path::Path};

pub fn prepare(out: &Path) {
    // A finite diagnostic invocation of the real authored appliance, not a new
    // workload implementation. Existing bench/HTTP profiles are unchanged.
    let source = construction::compile(4, 3000).unwrap();
    let pulse = PulseReadContract::prepare().unwrap();
    let pulse_kind = pulse.kind().clone();
    let pulse_offer = c::BackOfferBuilder::new(
        pulse_kind.clone(),
        c::Back {
            capability_id: PULSE_CAPABILITY.into(),
            execution_profile_id: PULSE_EXECUTION_PROFILE.into(),
            implementation_id: "fixture/pulse-read@1".into(),
            artifact_id: "fixture/pulse-artifact".into(),
            host_calls: vec![c::HostCallRequirement {
                contract_id: PULSE_READ_CALL.into(),
                target_kind: Some(pulse_kind.kind_id.clone()),
                maximum_in_flight: 1,
                maximum_input_bytes: PULSE_READ_MAXIMUM_BYTES,
                maximum_output_bytes: PULSE_READ_MAXIMUM_BYTES,
            }],
            resource_requirements: vec![c::resource_requirement(PULSE_ATTACHMENT_CLASS, 1)],
            authority_requirements: vec![c::AuthorityRequirement {
                contract_id: PULSE_AUTHORITY.into(),
                host_call_contract_id: PULSE_READ_CALL.into(),
                subject_kind: pulse_kind.kind_id,
            }],
        },
    )
    .build();
    let mut tick = conduit_time::tick_semantic_contract();
    tick.limits.max_queue_bytes = 4096;
    let timer = c::BackOfferBuilder::new(
        tick.clone(),
        c::Back {
            capability_id: "fixture/appliance/timer".into(),
            execution_profile_id: "fixture/appliance/timer@1".into(),
            implementation_id: "fixture/appliance/timer@1".into(),
            artifact_id: "fixture/appliance/timer@1".into(),
            host_calls: vec![c::HostCallRequirement {
                contract_id: c::WAIT_HOST_CALL_CONTRACT.into(),
                target_kind: Some(tick.kind_id),
                maximum_in_flight: 1,
                maximum_input_bytes: 1024,
                maximum_output_bytes: 1024,
            }],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build();
    // These are inert prototype selections. Runtime must bind its actual Pico
    // owner and independent current-Boot possession before entering Play.
    let mut capabilities = vec![pulse_offer, timer];
    capabilities.extend(
        compile_offer_templates(&source)
            .unwrap()
            .into_iter()
            .map(|(_, offer)| offer),
    );
    let host = c::HostAdvertisement {
        declared_name: None,
        protocol_version: c::PROTOCOL_VERSION,
        host_id: "fixture/environment".into(),
        boot_id: "make/inert-appliance".into(),
        offer_generation: c::OfferGeneration(1),
        profile: "fixture/appliance".into(),
        bases: vec![c::BaseProviderAdvertisement {
            base_id: "fixture/pulse-base".into(),
            provider_instance_id: "fixture/pulse-provider".into(),
            provider_generation: 1,
            implementation_id: "fixture/pulse-base@1".into(),
            mechanism_family: PULSE_ATTACHMENT_CLASS.into(),
            enforcement_class: c::BaseEnforcementClass::Cooperative,
            lifecycle: c::BaseLifecycle::Ready,
            capability_ids: vec![PULSE_CAPABILITY.into()],
            resource_pool_ids: vec!["fixture/pulse-resource".into()],
        }],
        resources: vec![c::resource_offer(
            "fixture/pulse-resource",
            PULSE_ATTACHMENT_CLASS,
            1,
        )],
        capabilities,
        planner_capabilities: vec![],
    };
    let grant = c::AuthorityGrant {
        grant_id: "fixture/pulse-grant".into(),
        contract_id: PULSE_AUTHORITY.into(),
        host_call_contract_id: PULSE_READ_CALL.into(),
        subject_kind: PULSE_READ_KIND.into(),
        host_id: host.host_id.clone(),
        boot_id: host.boot_id.clone(),
        capability_id: PULSE_CAPABILITY.into(),
    };
    let plan = source
        .plan_local(&host, &["conduit.base/local@1".into()], &[grant])
        .unwrap();
    let material = ApplianceMakeMaterial::from_checked(&source, plan).unwrap();
    let mut includes = String::from("const APPLIANCE_PLACEMENTS: &[(&str, &[u8])] = &[\n");
    for (index, placement) in material.placements().iter().enumerate() {
        let file = format!("appliance-placement-{index}.json");
        // The opaque runtime selection retains the complete contract digest.
        // The initialized Back must reproduce it; omit the duplicate expected
        // contract from each flash frame to avoid decoding it a second time.
        let mut frame = placement.clone();
        frame.semantic_contract = c::KindSemanticContract::default();
        fs::write(out.join(&file), serde_json::to_vec(&frame).unwrap()).unwrap();
        includes.push_str(&format!(
            "({:?}, include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{file}\"))),\n",
            placement.placement_id.as_str()
        ));
    }
    includes.push_str("];\n");
    fs::write(out.join("appliance-placements.rs"), includes).unwrap();
    let bytes = serde_json::to_vec(&material).unwrap();
    fs::write(out.join("appliance-material.json"), bytes).unwrap();
    for file in [
        "appliance_image.rs",
        "src/appliance_probe.rs",
        "src/appliance_native.rs",
        "../../../../bodies/environment/profiles/appliance.conduit",
        "../../../../bodies/environment/profiles/sampling.conduit",
        "../../../../bodies/environment/runtime/src/appliance/make_material.rs",
        "../../../../bodies/environment/runtime/src/appliance/software_make.rs",
        "../../../../bodies/environment/runtime/src/appliance/make_consuming.rs",
        "../../../../bodies/environment/runtime/src/appliance/software_stream.rs",
        "../../../../bodies/environment/runtime/src/appliance/preparation_layout.rs",
        "../../../../bodies/environment/runtime/src/appliance/preparation.rs",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
}
