//! Membership advertises installed local, DOM Mask, and live webchat Backs.
use conduit_core::{BootId, HostAdvertisement, HostId};

pub(crate) fn advertisement(host_id: HostId, boot_id: BootId) -> HostAdvertisement {
    let local = super::advertisement(host_id.clone(), boot_id.clone());
    let mut advertised = crate::webchat::admission_advertisement(host_id, boot_id);
    for offer in local.capabilities {
        advertised
            .capabilities
            .retain(|prior| prior.capability_id != offer.capability_id);
        advertised.capabilities.push(offer);
    }
    // The DOM Mask has its own bounded face executor and is not a
    // general workload Back in the ordinary browser plot runner.
    for mask in [
        super::dom_mask::offer(),
        super::dom_mask::configured_offer(),
    ] {
        advertised
            .capabilities
            .retain(|prior| prior.capability_id != mask.capability_id);
        advertised.capabilities.push(mask);
    }
    for resource in local.resources {
        advertised
            .resources
            .retain(|prior| prior.pool_id != resource.pool_id);
        advertised.resources.push(resource);
    }
    advertised
        .capabilities
        .sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
    advertised
        .resources
        .sort_by(|a, b| a.pool_id.cmp(&b.pool_id));
    advertised
}

/// Select the composed residents for an explicitly admitted Ambient Home profile.
/// Callers must bind this selection to the Boot before publishing its offer.
pub(crate) fn select_ambient_home(advertised: &mut HostAdvertisement, combined: bool) {
    use conduit_semantic_catalog as catalog;

    if combined {
        // One bounded pair of independent readers per observation pool.
        // The Host prepares one formatter per clock placement and binds the
        // same immutable deck to two separately prepared observation Backs.
        for resource in &mut advertised.resources {
            if matches!(
                resource.class_id.as_str(),
                crate::browser_civil_clock::CIVIL_CLOCK_RESOURCE
                    | super::ambient_wallpaper::RESOURCE
            ) {
                resource.capacity_units = super::ambient_wallpaper::MAX_READERS;
            }
        }
    }
    advertised.capabilities.retain(|candidate| {
        // This explicit profile trades capture acquisition for the two
        // composed Backs. Keep both standalone pairs and all grant checks.
        if combined {
            return !matches!(
                candidate.kind_id.as_str(),
                catalog::CAMERA_ACQUIRE_KIND
                    | catalog::MICROPHONE_ACQUIRE_KIND
                    | catalog::AMBIENT_HOME_OBSERVE_KIND
                    | catalog::AMBIENT_HOME_FACE_KIND
            );
        }
        !matches!(
            candidate.kind_id.as_str(),
            catalog::AMBIENT_CLOCK_KIND
                | catalog::AMBIENT_CLOCK_FACE_KIND
                | catalog::RESIDENT_WALLPAPER_KIND
                | catalog::RESIDENT_WALLPAPER_FACE_KIND
                | catalog::AMBIENT_HOME_OBSERVE_KIND
                | catalog::AMBIENT_HOME_FACE_KIND
        )
    });
    advertised.capabilities.extend([
        (super::ambient_home::SOURCE.offer)(),
        (super::ambient_home::FACE.offer)(),
    ]);
    advertised
        .capabilities
        .sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combined_profile_exchanges_only_capture_acquisition_for_home() {
        use conduit_semantic_catalog as catalog;

        let ordinary = advertisement("browser/combined".into(), "boot/combined".into());
        let mut combined = ordinary.clone();
        select_ambient_home(&mut combined, true);
        let removed: Vec<_> = ordinary
            .capabilities
            .iter()
            .filter(|offer| !combined.capabilities.contains(offer))
            .map(|offer| offer.kind_id.as_str())
            .collect();
        assert_eq!(removed.len(), 2);
        assert!(removed.contains(&catalog::CAMERA_ACQUIRE_KIND));
        assert!(removed.contains(&catalog::MICROPHONE_ACQUIRE_KIND));
        assert_eq!(combined.capabilities.len(), ordinary.capabilities.len());
        assert!(combined.capabilities.len() < conduit_body::MAX_CANDIDATE_CAPABILITIES);
        let changed: Vec<_> = combined
            .resources
            .iter()
            .filter(|r| !ordinary.resources.contains(r))
            .collect();
        assert_eq!(changed.len(), 2);
        assert!(changed.iter().all(|r| r.capacity_units == 2));
        for kind in [
            catalog::AMBIENT_HOME_OBSERVE_KIND,
            catalog::AMBIENT_HOME_FACE_KIND,
            catalog::AMBIENT_CLOCK_KIND,
            catalog::AMBIENT_CLOCK_FACE_KIND,
            catalog::RESIDENT_WALLPAPER_KIND,
            catalog::RESIDENT_WALLPAPER_FACE_KIND,
        ] {
            assert!(combined
                .capabilities
                .iter()
                .any(|offer| offer.kind_id.as_str() == kind));
        }
        assert!(
            serde_json::to_vec(&combined).unwrap().len()
                <= conduit_body::MAX_CANDIDATE_ADVERTISEMENT_BYTES as usize
        );
    }

    #[test]
    fn home_selection_changes_only_the_ambient_pairs_and_keeps_optional_offer_headroom() {
        let ordinary = advertisement("browser/home".into(), "boot/home".into());
        let mut home = ordinary.clone();
        select_ambient_home(&mut home, false);
        let added: Vec<_> = home
            .capabilities
            .iter()
            .filter(|offer| !ordinary.capabilities.contains(offer))
            .map(|offer| offer.kind_id.as_str())
            .collect();
        assert_eq!(
            added,
            [
                conduit_semantic_catalog::AMBIENT_HOME_OBSERVE_KIND,
                conduit_semantic_catalog::AMBIENT_HOME_FACE_KIND,
            ]
        );
        assert_eq!(
            ordinary
                .capabilities
                .iter()
                .filter(|offer| !home.capabilities.contains(offer))
                .count(),
            4
        );
        assert_eq!(home.resources, ordinary.resources);
        assert_eq!(home.host_id, ordinary.host_id);
        assert_eq!(home.boot_id, ordinary.boot_id);
        assert!(home.capabilities.len() + 2 <= conduit_body::MAX_CANDIDATE_CAPABILITIES);
        assert!(
            serde_json::to_vec(&home).unwrap().len()
                < conduit_body::MAX_CANDIDATE_ADVERTISEMENT_BYTES as usize
        );
        let selected = home.clone();
        select_ambient_home(&mut home, false);
        assert_eq!(home, selected);
    }

    #[test]
    fn membership_preserves_discoverable_offers_and_scoped_local_registry() {
        let host = HostId::from("browser/member".to_owned() + &"x".repeat(96));
        let boot = BootId::from("browser/boot".to_owned() + &"x".repeat(96));
        let advertised = advertisement(host.clone(), boot.clone());
        let local = crate::installed_browser::advertisement(host, boot);
        let execution = crate::installed_browser::execution_capability_ids();
        let scoped = super::super::audio_io::buffered_playback_offer();
        let mut expected: Vec<_> = local
            .capabilities
            .iter()
            .map(|offer| offer.capability_id.clone())
            .collect();
        expected.push(scoped.capability_id.clone());
        expected.sort();
        let mut actual = execution.clone();
        actual.sort();
        assert_eq!(actual, expected);
        assert!(!advertised.capabilities.contains(&scoped));
        assert!(!advertised
            .resources
            .iter()
            .any(|r| r.class_id.as_str() == super::super::audio_io::BUFFERED_PLAY_RESOURCE));
        assert!(execution.contains(&super::super::audio_filter::IMPLEMENTATION.into()));
        assert!(execution.contains(&"browser/dom-edit-document@1".into()));
        // The separately prepared Full owner Face can join the ordinary profile.
        assert!(advertised.capabilities.len() < conduit_body::MAX_CANDIDATE_CAPABILITIES);
        assert!(execution.contains(&"browser/patchbay-accept-interaction@1".into()));
        let patchbay = super::super::patchbay_ingress::offer();
        assert!(advertised.capabilities.contains(&patchbay));
        assert!(execution.contains(&patchbay.capability_id));
        assert_eq!(
            advertised
                .capabilities
                .iter()
                .filter(|offer| offer.capability_id == patchbay.capability_id)
                .count(),
            1,
            "canonical Patchbay ingress is one exact installed executable Back"
        );
        let component = super::super::dom_mask::configured_offer();
        assert!(advertised.capabilities.contains(&component));
        assert!(
            !execution.contains(&component.capability_id),
            "component Mask must not become an ordinary Body workload Back"
        );
        for offer in local.capabilities {
            assert!(advertised.capabilities.contains(&offer));
            assert!(execution.contains(&offer.capability_id));
        }
        assert!(advertised
            .capabilities
            .windows(2)
            .all(|pair| pair[0].capability_id < pair[1].capability_id));
        assert!(advertised
            .resources
            .windows(2)
            .all(|pair| pair[0].pool_id < pair[1].pool_id));
        let bytes = serde_json::to_vec(&advertised).unwrap();
        eprintln!(
            "browser membership advertisement: {} bytes, {} capabilities",
            bytes.len(),
            advertised.capabilities.len()
        );
        assert!(
            advertised.capabilities.len() <= conduit_body::MAX_CANDIDATE_CAPABILITIES,
            "installed membership advertisement has {} capabilities, above the admitted maximum {}",
            advertised.capabilities.len(),
            conduit_body::MAX_CANDIDATE_CAPABILITIES
        );
        assert!(
            bytes.len() + 1024 <= conduit_body::MAX_CANDIDATE_ADVERTISEMENT_BYTES as usize,
            "installed membership advertisement: {} bytes, {} capabilities",
            bytes.len(),
            advertised.capabilities.len()
        );
        let body = conduit_body::Body::born(
            conduit_core::SourceDocumentId::from("source/membership-budget"),
            conduit_core::CheckedPlotId::from("checked/membership-budget"),
            1,
            conduit_core::SignId::from("sign/membership-budget"),
        )
        .unwrap();
        let mut inventory = conduit_body::CandidateInventory::new(body.body_id).unwrap();
        let observation = conduit_body::CandidateObservation {
            advertisement: advertised.clone(),
            friendly_label: "Installed browser".into(),
            observed_binding_id: conduit_core::LinkBindingId::from("line/membership-budget"),
            observation_sign_id: conduit_core::SignId::from("sign/membership-observed"),
            proof_id: conduit_body::DiscoveryProofId::bind("proof/membership-budget").unwrap(),
            freshness_sequence: 1,
            encoded_bytes: u32::try_from(bytes.len() + 1024).unwrap(),
        };
        inventory.observe(observation).unwrap();
        assert_eq!(
            inventory.candidates[0].observation.advertisement,
            advertised
        );
    }
}
