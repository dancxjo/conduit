//! CPU-only composition of current owner authority and the portable native SDK.
//! Carrier Lines are explicit fixtures; this does not prove TLS, SDL or hardware.
use super::*;
use conduit_conduitos_mask_offer::NativeMaskStorageProfile;
use conduit_core::{
    BaseEnforcementClass, BaseLifecycle, BaseProviderAdvertisement, HostAdvertisement,
};
use conduit_face::{Face, MaskShow, OwnerFaceSnapshotRequest, PlannedMaskPlot};
use conduitos::{
    display::{DisplayError, DisplayFormat, PixelTarget},
    native_compositor::PreparedCompositorBacking,
    native_face_scene::NativeFaceScene,
    product_bases::{
        NoNativeMaskImages, PreparedNativeMask, RetainedNativeMaskStorage, UnboundNativeMaskStorage,
    },
};

fn selected_offer() -> HostAdvertisement {
    let mut full = host("host/current-native-member", "boot/current-native-member")
        .advertisement()
        .clone();
    let provider = conduit_core::BaseProviderEntry {
        base_id: "display/current".into(),
        provider_instance_id: "display/current/1".into(),
        provider_generation: 1,
        implementation_id: "display/linear-framebuffer@1".into(),
        mechanism_family: "display/scanout".into(),
        enforcement_class: BaseEnforcementClass::Cooperative,
        lifecycle: BaseLifecycle::Ready,
        capabilities: vec![],
        resources: vec![conduit_core::resource_offer(
            "display/current/show",
            conduit_face::SHOW_RESOURCE_CLASS,
            1,
        )],
    };
    let native = conduit_conduitos_mask_offer::native_host_advertisement(
        &full.host_id,
        &full.boot_id,
        1,
        &provider,
    );
    full.capabilities.retain(|c| {
        !native
            .capabilities
            .iter()
            .any(|n| n.capability_id == c.capability_id)
    });
    full.capabilities.extend(native.capabilities.clone());
    full.resources
        .retain(|r| !native.resources.iter().any(|n| n.pool_id == r.pool_id));
    full.resources.extend(native.resources.clone());
    full.bases.push(BaseProviderAdvertisement {
        base_id: provider.base_id,
        provider_instance_id: provider.provider_instance_id,
        provider_generation: 1,
        implementation_id: provider.implementation_id,
        mechanism_family: provider.mechanism_family,
        enforcement_class: provider.enforcement_class,
        lifecycle: provider.lifecycle,
        capability_ids: native
            .capabilities
            .iter()
            .filter(|c| c.kind_id.as_str() != conduit_face::FACE_TEE_KIND)
            .map(|c| c.capability_id.clone())
            .collect(),
        resource_pool_ids: native.resources.iter().map(|r| r.pool_id.clone()).collect(),
    });
    full.capabilities
        .sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
    full.resources.sort_by(|a, b| a.pool_id.cmp(&b.pool_id));
    // The complete IMAGE-shaped offer retains its source profile. The fixture
    // does not initialize equipment or claim an actual made IMAGE receipt.
    full.profile = format!("sha256:{}", "a".repeat(64)).into();
    full
}
fn lines(
    owner: &HostAdvertisement,
    member: &HostAdvertisement,
) -> (conduit_core::LineOffer, conduit_core::LineOffer) {
    let make = |direction: &str, source: &HostAdvertisement, sink: &HostAdvertisement| {
        let mut line = conduit_core::process_owned_line_offer_with_limits(
            &format!("line/current-native/{direction}"),
            &format!("binding/current-native/{direction}"),
            "conduit.base/websocket-rfc6455@1".into(),
            "base-instance/current-native",
            source,
            sink,
            conduit_core::LinkLimits {
                maximum_in_flight_items: 1,
                maximum_payload_bytes: 64 * 1024,
                maximum_buffered_bytes: 128 * 1024,
                maximum_frame_bytes: 8192,
            },
        );
        line.binding.credential =
            conduit_core::LinkCredentialReference::Opaque("credential/current-native".into());
        line.binding.authority =
            conduit_core::LinkAuthorityReference::Grant("grant/current-native".into());
        line.contract.scope = conduit_core::LineScope::RoutedNetwork;
        line.contract.security = conduit_core::LineSecurity::AuthenticatedEncrypted;
        line
    };
    (make("face", owner, member), make("return", member, owner))
}
struct CpuDisplay {
    commits: usize,
}
impl PixelTarget for CpuDisplay {
    fn format(&self) -> DisplayFormat {
        DisplayFormat {
            width: 640,
            height: 480,
            pitch: 2560,
            bits_per_pixel: 32,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
        }
    }
    fn write_pixel(&mut self, _: u32, _: u32, _: u32) -> Result<(), DisplayError> {
        Ok(())
    }
    fn commit_frame(&mut self) -> Result<(), DisplayError> {
        self.commits += 1;
        Ok(())
    }
}
fn sdk(planned: PlannedMaskPlot) -> PreparedNativeMask {
    let profile = NativeMaskStorageProfile::Standard;
    let kernel = UnboundNativeMaskStorage::prepare(
        profile,
        RetainedNativeMaskStorage::required_store_bytes(profile).unwrap(),
    )
    .unwrap();
    let raster = PreparedCompositorBacking::prepare(
        "surface/current-native",
        640,
        480,
        PreparedCompositorBacking::required_bytes(640, 480).unwrap(),
    )
    .unwrap();
    PreparedNativeMask::bind(
        planned,
        kernel,
        raster,
        profile,
        "surface/current-native".into(),
        "display/current".into(),
    )
    .unwrap()
}
fn present(
    sdk: &mut PreparedNativeMask,
    face: &Face,
    sequence: u64,
    display: &mut CpuDisplay,
) -> MaskShow {
    sdk.present_for_preparation(
        face.clone(),
        sequence,
        &face.subjects[0].identity,
        |face, w, h| NativeFaceScene::prepare(face, w, h),
        None,
        &mut NoNativeMaskImages,
        display,
        |_| Ok(()),
    )
    .unwrap();
    sdk.show().unwrap().clone()
}
#[test]
fn current_member_full_selected_offer_commits_and_renews_exact_sdk_show() {
    let (mut owner, root, _) = setup();
    owner.prepare_current_member_carrier_receiver().unwrap();
    let offered = selected_offer();
    assert_ne!(offered.profile.as_str(), "conduitos/mask-host@1");
    let planned =
        conduit_conduitos_mask_offer::prepare_selected_host_native_stage_from_offer(&offered)
            .unwrap()
            .planned_mask;
    let invitation = owner.issue_invitation(&root, 60, None).unwrap();
    let secret = SpawnInvitationSecret::from_csprng_bytes(invitation.secret).unwrap();
    let receipt = owner
        .admit_invited(
            &root,
            PortableSpawnAdmissionRequest {
                schema: SPAWN_ADMISSION_REQUEST_SCHEMA.into(),
                invitation_id: invitation.claim.invitation_id.clone(),
                body_id: invitation.claim.body_id.clone(),
                host_advertisement: offered.clone(),
                nonce: invitation.claim.nonce,
                signature: secret
                    .sign(&invitation.claim.signing_transcript(
                        &offered.host_id,
                        &offered.boot_id,
                        offered.offer_generation,
                    ))
                    .to_vec(),
                membership_admitted: false,
                plan_created: false,
                play_created: false,
            },
            offered.host_id.as_str(),
        )
        .unwrap();
    let expiry = crate::durable_host::current_time_millis().unwrap() + 60_000;
    let (challenge, receiver_signature) = owner
        .begin_current_member_carrier(
            &receipt.credential,
            &offered,
            "line/current-native/auth".into(),
            conduit_core::LineSecurity::AuthenticatedEncrypted,
            expiry,
            128,
        )
        .unwrap();
    let signature = secret.sign(&conduit_body::challenge_transcript_digest(&challenge));
    conduit_body::FederatedReceivingSession::establish(
        challenge.clone(),
        signature,
        receiver_signature,
        crate::durable_host::current_time_millis().unwrap(),
    )
    .unwrap();
    let authenticated = owner
        .complete_current_member_carrier(&challenge, signature)
        .unwrap();
    assert!(authenticated.membership_current && authenticated.credential_current);
    let member =
        crate::durable_host::owner::MemberPresentationBasis::from_join_receipt(&receipt).unwrap();
    let (face_line, return_line) = lines(owner.host.advertisement(), &offered);
    let seal = owner
        .seal_native_mask_route(&member, &face_line, &return_line, expiry)
        .unwrap();
    assert_eq!(seal.planned_mask, planned);
    let request = OwnerFaceSnapshotRequest {
        schema: conduit_face::OWNER_FACE_REQUEST_SCHEMA.into(),
        credential_id: receipt.credential.credential_id.as_str().into(),
        body_id: receipt.credential.body_id.clone(),
        part_id: receipt.credential.part_id.clone(),
        host_id: receipt.credential.host_id.clone(),
        boot_id: receipt.credential.boot_id.clone(),
        last_seen_revision: None,
        last_seen_identity: None,
    };
    let face = owner.face_snapshot(&request).unwrap();
    let mut sdk = sdk(seal.planned_mask.clone());
    let mut display = CpuDisplay { commits: 0 };
    let show = present(&mut sdk, &face, 1, &mut display);
    assert!(
        display.commits > 0,
        "pixels must commit before owner acknowledgement"
    );
    let first_commits = display.commits;
    assert!(
        owner.validate_native_mask_show(&request, &show).is_err(),
        "membership and committed pixels alone do not acknowledge a Show"
    );
    owner.acknowledge_native_mask_show(&request, &show).unwrap();
    owner.validate_native_mask_show(&request, &show).unwrap();
    let mut tampered = show.clone();
    tampered.show.boot_id = "boot/tampered".into();
    assert!(owner
        .validate_native_mask_show(&request, &tampered)
        .is_err());
    let mut stale_request = request.clone();
    stale_request.boot_id = "boot/stale".into();
    assert!(owner
        .validate_native_mask_show(&stale_request, &show)
        .is_err());
    // A fresh finite route clears acknowledgement even when semantic Face is
    // unchanged. Same owner/raster publishes a distinct committed SDK Show.
    let renewed = owner
        .seal_native_mask_route(&member, &face_line, &return_line, expiry - 1)
        .unwrap();
    assert_eq!(renewed.face_id, seal.face_id);
    assert_eq!(owner.face_snapshot(&request).unwrap(), face);
    assert!(owner.validate_native_mask_show(&request, &show).is_err());
    let next = present(&mut sdk, &face, 2, &mut display);
    assert_ne!(next.show_id, show.show_id);
    assert!(
        display.commits > first_commits,
        "renewed Show needs a fresh committed frame"
    );
    owner.acknowledge_native_mask_show(&request, &next).unwrap();
    owner.validate_native_mask_show(&request, &next).unwrap();
    assert!(owner.validate_native_mask_show(&request, &show).is_err());
    owner
        .retire_current_member_carrier(&authenticated.session_id)
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}
