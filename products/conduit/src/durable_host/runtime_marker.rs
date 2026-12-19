//! Keep the installed service marker consistent with its one live Host's
//! published offer generation as a selected local provider comes and goes.

use super::{RUNTIME_SCHEMA, bounded_read, write_json_atomic};
use conduit_core::{
    AuthorityGrant, BootId, HostId, OfferGeneration, RealizationAdvertisement, ResourceObservation,
};
use conduit_std_host::StdHost;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct RuntimeStatus {
    pub(super) schema: String,
    pub(super) host_id: String,
    pub(super) boot_id: String,
    pub(super) offer_generation: u64,
    pub(super) process_id: u32,
    pub(super) release_bundle_sha256: String,
    pub(super) body_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) spoken_planning: Option<SpokenPlanning>,
}

/// Offer-generation evidence emitted by the Host that initialized the equipment.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct SpokenPlanning {
    authority_grants: Vec<AuthorityGrant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    speaker: Option<SpeakerObservation>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SpeakerObservation {
    realization: RealizationAdvertisement,
    resource: ResourceObservation,
}

impl SpokenPlanning {
    pub(super) fn observe(host: &StdHost) -> Option<Self> {
        let offers = &host.advertisement().capabilities;
        let offers_implementation = |implementation: &str| {
            offers
                .iter()
                .any(|offer| offer.implementation.implementation_id.as_str() == implementation)
        };
        let mut authority_grants = Vec::new();
        if offers_implementation(conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION) {
            authority_grants.extend(
                host.standing_microphone_authority_grant("grant/installed-standing-microphone")
                    .ok(),
            );
        }
        if offers_implementation(conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION) {
            authority_grants.extend(host.reply_streaming_speech_authority_grant().ok());
        }
        let speaker =
            offers_implementation(conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION)
                .then(|| host.selected_observed_speaker_for_reading().ok())
                .flatten()
                .map(|(grant, realization, resource)| {
                    authority_grants.push(grant);
                    SpeakerObservation {
                        realization,
                        resource,
                    }
                });
        (!authority_grants.is_empty()).then_some(Self {
            authority_grants,
            speaker,
        })
    }
}

pub(crate) fn refresh_offer_generation(
    state_dir: &Path,
    host: &HostId,
    boot: &BootId,
    next: OfferGeneration,
) -> Result<(), String> {
    let path = state_dir.join("runtime.json");
    let bytes = bounded_read(&path, 64 * 1024)?;
    let mut status: RuntimeStatus = serde_json::from_slice(&bytes)
        .map_err(|error| format!("decode durable Host runtime marker: {error}"))?;
    if status.schema != RUNTIME_SCHEMA
        || status.host_id != host.as_str()
        || status.boot_id != boot.as_str()
        || status.process_id != std::process::id()
        || status.offer_generation >= next.0
    {
        return Err("durable-host-marker-stale-generation".into());
    }
    status.offer_generation = next.0;
    status.spoken_planning = None;
    write_json_atomic(&path, &status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_back_changes_can_advance_more_than_one_generation() {
        let root = std::env::temp_dir().join(format!(
            "conduit-todo-runtime-marker-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let host = HostId::from("host/todo-marker");
        let boot = BootId::from("boot/todo-marker");
        write_json_atomic(
            &root.join("runtime.json"),
            &RuntimeStatus {
                schema: RUNTIME_SCHEMA.into(),
                host_id: host.as_str().into(),
                boot_id: boot.as_str().into(),
                offer_generation: 1,
                process_id: std::process::id(),
                body_id: None,
                spoken_planning: Some(SpokenPlanning {
                    authority_grants: Vec::new(),
                    speaker: None,
                }),
                release_bundle_sha256: format!("sha256:{}", "0".repeat(64)),
            },
        )
        .unwrap();
        refresh_offer_generation(&root, &host, &boot, OfferGeneration(3)).unwrap();
        let status: RuntimeStatus =
            serde_json::from_slice(&std::fs::read(root.join("runtime.json")).unwrap()).unwrap();
        assert_eq!(status.offer_generation, 3);
        assert!(status.spoken_planning.is_none());
        assert!(refresh_offer_generation(&root, &host, &boot, OfferGeneration(3)).is_err());
        assert!(refresh_offer_generation(&root, &host, &boot, OfferGeneration(2)).is_err());
        assert!(
            refresh_offer_generation(
                &root,
                &host,
                &BootId::from("boot/other"),
                OfferGeneration(4)
            )
            .is_err()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
