use super::*;
use conduit_core::*;
fn selected() -> HostAdvertisement {
    let mut host = renderer_host_for_profile(
        Adapter::Native,
        &"host/selected".into(),
        &"boot/selected".into(),
        7,
        None,
        NativeMaskStorageProfile::Standard,
    );
    host.profile = alloc::format!("sha256:{}", "a".repeat(64)).into();
    host.bases.push(BaseProviderAdvertisement {
        base_id: "display/main".into(),
        provider_instance_id: "display/current".into(),
        provider_generation: 7,
        implementation_id: "display/linear-framebuffer@1".into(),
        mechanism_family: "display/scanout".into(),
        enforcement_class: BaseEnforcementClass::Cooperative,
        lifecycle: BaseLifecycle::Ready,
        capability_ids: host
            .capabilities
            .iter()
            .filter(|c| c.kind_id.as_str() != conduit_face::FACE_TEE_KIND)
            .map(|c| c.capability_id.clone())
            .collect(),
        resource_pool_ids: host.resources.iter().map(|r| r.pool_id.clone()).collect(),
    });
    host
}
#[test]
fn selected_profile_retains_actual_identity_and_ordinary_profile_gate() {
    let host = selected();
    assert!(prepare_advertised_native_stage_from_offer(&host, None).is_err());
    let stage = prepare_selected_host_native_stage_from_offer(&host).unwrap();
    assert!(verify_plan(&stage.planned_mask.plan));
    assert_eq!(stage.planned_mask.plan.fragments[0].host_id, host.host_id);
    assert_eq!(stage.planned_mask.plan.fragments[0].boot_id, host.boot_id);
    assert_eq!(
        host.profile.as_str(),
        alloc::format!("sha256:{}", "a".repeat(64))
    );
}
#[test]
fn digest_alone_or_stale_or_modified_native_closure_is_not_admitted() {
    let host = selected();
    for mutation in 0..8 {
        let mut bad = host.clone();
        match mutation {
            0 => {
                bad.capabilities.remove(0);
            }
            1 => bad.capabilities.push(bad.capabilities[0].clone()),
            2 => bad.capabilities[0].limits.max_queue_bytes += 1,
            3 => bad.bases[0].provider_generation -= 1,
            4 => bad.bases[0].lifecycle = BaseLifecycle::Lost,
            5 => bad.bases[0].resource_pool_ids.clear(),
            6 => bad.resources[0].capacity_units += 1,
            _ => bad.profile = "sha256:ABC".into(),
        }
        assert!(
            prepare_selected_host_native_stage_from_offer(&bad).is_err(),
            "mutation {mutation}"
        );
    }
}
