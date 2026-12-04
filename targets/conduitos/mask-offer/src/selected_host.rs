//! Plan over an IMAGE-selected native closure without changing its Host profile.
use super::*;
use conduit_core::{BaseEnforcementClass, BaseLifecycle};

/// Exact selected-host native closure. A source-derived profile digest is not
/// renderer readiness: every ordinary native Back and its provider are checked.
/// This admits the standard flat Mask only, with the original complete offer.
/// Membership, live provider custody, Lines and Show acknowledgement remain
/// separate obligations of the calling owner and actual hosted consumer.
pub fn prepare_selected_host_native_stage_from_offer(
    host: &HostAdvertisement,
) -> Result<MaskStage, MaskOfferError> {
    admit(host)?;
    prepare_admitted_stage(Adapter::Native, host, NativeMaskStorageProfile::Standard)
}
fn admit(host: &HostAdvertisement) -> Result<(), MaskOfferError> {
    let refuse = MaskOfferError::InvalidPlan;
    let Some(digest) = host.profile.as_str().strip_prefix("sha256:") else {
        return Err(refuse);
    };
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || host.protocol_version != PROTOCOL_VERSION
        || host.offer_generation.0 == 0
    {
        return Err(refuse);
    }
    let expected = renderer_host_for_profile(
        Adapter::Native,
        &host.host_id,
        &host.boot_id,
        host.offer_generation.0,
        None,
        NativeMaskStorageProfile::Standard,
    );
    // Do not infer a larger storage profile or accept similar implementation
    // names. The current selected IMAGE must offer the exact closed contracts.
    for offer in &expected.capabilities {
        let mut matching = host
            .capabilities
            .iter()
            .filter(|c| c.capability_id == offer.capability_id);
        if matching.next() != Some(offer) || matching.next().is_some() {
            return Err(refuse);
        }
    }
    let mut providers = host.bases.iter().filter(|base| {
        base.implementation_id.as_str() == "display/linear-framebuffer@1"
            && base.mechanism_family.as_str() == "display/scanout"
    });
    let base = providers.next().ok_or(refuse)?;
    if providers.next().is_some()
        || base.lifecycle != BaseLifecycle::Ready
        || base.enforcement_class != BaseEnforcementClass::Cooperative
        || base.provider_generation != host.offer_generation.0
        || base.provider_instance_id.as_str().is_empty()
    {
        return Err(refuse);
    }
    for offer in expected
        .capabilities
        .iter()
        .filter(|c| c.kind_id.as_str() != conduit_face::FACE_TEE_KIND)
    {
        if base
            .capability_ids
            .iter()
            .filter(|id| **id == offer.capability_id)
            .count()
            != 1
        {
            return Err(refuse);
        }
    }
    for class in [
        conduit_face::SHOW_RESOURCE_CLASS,
        "conduit.resource/conduitos-human-input@1",
    ] {
        let mut resources = host
            .resources
            .iter()
            .filter(|r| r.class_id.as_str() == class);
        let resource = resources.next().ok_or(refuse)?;
        if resources.next().is_some()
            || resource.capacity_units != 1
            || resource.compute.is_some()
            || resource.content.is_some()
            || base
                .resource_pool_ids
                .iter()
                .filter(|id| **id == resource.pool_id)
                .count()
                != 1
        {
            return Err(refuse);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
