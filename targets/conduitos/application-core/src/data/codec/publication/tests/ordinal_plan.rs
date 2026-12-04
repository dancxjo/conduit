//! Complete current native Plan/Show composition, with no hardware claim.
use super::*;
use conduit_conduitos_mask_offer::{Adapter, prepare_stage};
use conduit_core::{
    BaseEnforcementClass, BaseLifecycle, BaseProviderEntry, BootId, HostId, SignId,
    bind_active_play, resource_offer,
};
use conduit_face::ManifestationLifecycle;

fn native_fixture() -> Command {
    let host = HostId::from("host/native-publication-codec");
    let boot = BootId::from("boot/native-publication-codec");
    let provider = BaseProviderEntry {
        base_id: "native-publication/framebuffer".into(),
        provider_instance_id: "native-publication/framebuffer/provider/1".into(),
        provider_generation: 1,
        implementation_id: "conduitos/framebuffer@1".into(),
        mechanism_family: "conduitos.base/framebuffer@1".into(),
        enforcement_class: BaseEnforcementClass::ConduitOsKernelEnforced,
        lifecycle: BaseLifecycle::Ready,
        capabilities: vec![],
        resources: vec![resource_offer(
            "native-publication/framebuffer/surface",
            conduit_face::SHOW_RESOURCE_CLASS,
            1,
        )],
    };
    let planned = prepare_stage(Adapter::Native, &host, &boot, 1, Some(&provider))
        .unwrap()
        .planned_mask;
    let terminal = planned.show_placement();
    let active = bind_active_play(
        &planned.plan.plan_id,
        &terminal.host_id,
        &terminal.boot_id,
        1,
    );
    let mut command = fixture();
    let Command::PatchbayPublish { face, show, .. } = &mut command else {
        unreachable!()
    };
    *show = MaskShow::prepared(
        &planned,
        face,
        active,
        face.subjects[0].identity.clone(),
        "display/native-publication-codec".into(),
        SignId::from("native-codec/prepared"),
    )
    .unwrap()
    .transition(
        ManifestationLifecycle::Available,
        SignId::from("native-codec/available"),
    )
    .unwrap();
    command
}

#[test]
fn current_native_plan_and_acknowledged_show_round_trip_without_authority_changes() {
    let command = native_fixture();
    let Command::PatchbayPublish { face, show, .. } = &command else {
        unreachable!()
    };
    show.validate(face).unwrap();
    assert!(conduit_core::verify_plan(&show.planned_mask.plan));
    assert!(
        show.planned_mask
            .plan
            .fragments
            .iter()
            .flat_map(|f| &f.placements)
            .any(|p| p.base.is_some())
    );
    let public = serde_json::to_vec(&command).unwrap();
    let bytes = encode_command(&command).unwrap();
    let decoded = Workspace::new().unwrap().decode_command(&bytes).unwrap();
    let Command::PatchbayPublish {
        face: actual,
        show: actual_show,
        ..
    } = &decoded
    else {
        unreachable!()
    };
    assert_eq!(actual, face);
    assert_eq!(actual_show, show);
    actual_show.validate(actual).unwrap();
    assert!(conduit_core::verify_plan(&actual_show.planned_mask.plan));
    assert_eq!(serde_json::to_vec(&decoded).unwrap(), public);

    let mut plain = vec![0; MAX_PLAN_CBOR_BYTES];
    let mut ordinal = vec![0; MAX_PLAN_CBOR_BYTES];
    let original_bytes =
        super::super::super::finite_cbor::encode(&show.planned_mask.plan, &mut plain).unwrap();
    let ordinal_bytes = super::super::super::finite_cbor::encode(
        &super::super::super::finite_cbor::OrdinalPlan(&show.planned_mask.plan),
        &mut ordinal,
    )
    .unwrap();
    assert!(ordinal_bytes < original_bytes);
    use super::super::super::finite_cbor::{decode_preflighted, text_work};
    text_work::reset();
    let plain_plan: conduit_core::Plan = decode_preflighted(&plain[..original_bytes]).unwrap();
    let plain_work = text_work::read();
    text_work::reset();
    let ordinal_plan: conduit_core::Plan = decode_preflighted(&ordinal[..ordinal_bytes]).unwrap();
    let ordinal_work = text_work::read();
    assert_eq!(plain_plan, show.planned_mask.plan);
    assert_eq!(ordinal_plan, plain_plan);
    assert!(ordinal_work.text_bytes < plain_work.text_bytes);
    assert!(ordinal_work.named_identifiers < plain_work.named_identifiers);
    std::println!("native_plan_decode_text old={plain_work:?} ordinal={ordinal_work:?}");
    std::println!(
        "native_plan_wire original={original_bytes} ordinal={ordinal_bytes} publication={}",
        bytes.len()
    );
}

#[test]
fn numeric_and_text_names_cannot_supply_the_same_plan_field_twice() {
    let original = encode_command(&native_fixture()).unwrap();
    let mut value: ciborium::Value = ciborium::de::from_reader(&original[MAGIC.len()..]).unwrap();
    let plan = field_mut(
        field_mut(field_mut(&mut value, "show"), "planned_mask"),
        "plan",
    );
    let plan_id = plan
        .as_map()
        .unwrap()
        .iter()
        .find(|(key, _)| key.as_integer().is_some_and(|n| u64::try_from(n) == Ok(0)))
        .unwrap()
        .1
        .clone();
    plan.as_map_mut()
        .unwrap()
        .push((ciborium::Value::Text("plan_id".into()), plan_id));
    let mut bytes = MAGIC.to_vec();
    ciborium::ser::into_writer(&value, &mut bytes).unwrap();
    assert_eq!(super::super::preflight(&bytes), Ok(()));
    assert_eq!(
        Workspace::new().unwrap().decode_command(&bytes).err(),
        Some(Refusal::Malformed)
    );
}
