//! Explicit Ryan provider attachment for the resident hosted Body.

use super::{
    file_identity::file_digest, profile::RYAN_IMAGE, speech_frontend::RyanSpeechFrontend,
    speech_stream::PreparedRyanStream, NativeBackingGrant, NativeCpuProfile, PreparedNativeSpeech,
};
use conduit_ai::imported_onnx::ImportedOnnxResource;
use conduit_core::*;
use conduit_std_offers::*;
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::Mutex, time::Duration};

pub struct RyanBodyProvider {
    worker: PathBuf,
    pronunciation_library: PathBuf,
    reference_frontend: Mutex<Option<RyanSpeechFrontend>>,
    phonemizer_config: Vec<u8>,
    resource: ImportedOnnxResource,
    profile: NativeCpuProfile,
    backing: NativeBackingGrant,
    worker_digest: [u8; 32],
    pronunciation_digest: [u8; 32],
    pool: ResourceOffer,
    grant: AuthorityGrant,
    generation: OfferGeneration,
    reply_events: bool,
    image_lease: Option<crate::kernel_preparation::ImageMemoryLease>,
}

impl RyanBodyProvider {
    /// Prepare the pinned local Ryan voice and its native ONNX worker.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_local(
        host: &HostAdvertisement,
        worker: PathBuf,
        pronunciation_library: PathBuf,
        config: Vec<u8>,
        checkpoint: &std::path::Path,
        runtime_library: String,
        grant_id: &str,
        reviewed_identity: Option<[u8; 32]>,
        maximum_calls: u16,
    ) -> Result<Self, String> {
        Self::prepare_local_mode(
            &host_configuration(host),
            worker,
            pronunciation_library,
            config,
            checkpoint,
            runtime_library,
            grant_id,
            reviewed_identity,
            maximum_calls,
            256 * 1024 * 1024,
            false,
        )
    }

    #[cfg(feature = "playback-fixture")]
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_local_reply_events_fixture(
        host: &HostAdvertisement,
        worker: PathBuf,
        pronunciation_library: PathBuf,
        config: Vec<u8>,
        checkpoint: &std::path::Path,
        runtime_library: String,
        grant_id: &str,
        reviewed_identity: Option<[u8; 32]>,
        maximum_calls: u16,
    ) -> Result<Self, String> {
        Self::prepare_local_mode(
            &host_configuration(host),
            worker,
            pronunciation_library,
            config,
            checkpoint,
            runtime_library,
            grant_id,
            reviewed_identity,
            maximum_calls,
            256 * 1024 * 1024,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_local_mode(
        host: &crate::StdHostConfig,
        worker: PathBuf,
        pronunciation_library: PathBuf,
        config: Vec<u8>,
        checkpoint: &std::path::Path,
        runtime_library: String,
        grant_id: &str,
        reviewed_identity: Option<[u8; 32]>,
        maximum_calls: u16,
        private_backing_bytes: u64,
        reply_events: bool,
    ) -> Result<Self, String> {
        let resource = super::ryan_local::load_checkpoint(checkpoint)?;
        Self::prepare(
            host,
            worker,
            pronunciation_library,
            config,
            resource,
            NativeCpuProfile {
                runtime_library,
                runtime_sha256: super::profile::RUNTIME_SHA256,
                maximum_calls,
            },
            NativeBackingGrant {
                maximum_private_bytes: private_backing_bytes,
                maximum_fixed_mapping_bytes: 512 * 1024 * 1024,
            },
            grant_id,
            reviewed_identity,
            reply_events,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare(
        host: &crate::StdHostConfig,
        worker: PathBuf,
        pronunciation_library: PathBuf,
        config: Vec<u8>,
        resource: ImportedOnnxResource,
        profile: NativeCpuProfile,
        backing: NativeBackingGrant,
        grant_id: &str,
        reviewed_identity: Option<[u8; 32]>,
        reply_events: bool,
    ) -> Result<Self, String> {
        profile.validate().map_err(refusal)?;
        backing.validate().map_err(refusal)?;
        if u32::from(profile.maximum_calls) > RYAN_MAXIMUM_SEGMENTS {
            return Err("Ryan worker exceeds its qualified call limit".into());
        }
        RYAN_IMAGE
            .verify(resource.resource().bytes())
            .map_err(refusal)?;
        let worker_digest = file_digest(&worker).map_err(refusal)?;
        let pronunciation_digest = file_digest(&pronunciation_library).map_err(refusal)?;
        if file_digest(std::path::Path::new(&profile.runtime_library)).map_err(refusal)?
            != profile.runtime_sha256
        {
            return Err("Ryan runtime identity changed".into());
        }
        let mut identity = Sha256::new();
        for digest in [
            worker_digest,
            pronunciation_digest,
            profile.runtime_sha256,
            RYAN_IMAGE.sha256,
            Sha256::digest(&config).into(),
        ] {
            identity.update(digest);
        }
        identity.update(profile.maximum_calls.to_le_bytes());
        let identity: [u8; 32] = identity.finalize().into();
        if reviewed_identity.is_some_and(|reviewed| reviewed != identity) {
            return Err("prepared Ryan provider differs from the reviewed content identity".into());
        }
        super::speech_tokens::RyanSpeechTokens::prepare(&config).map_err(refusal)?;
        super::speech_frontend::verify_ryan_library(&pronunciation_library).map_err(refusal)?;
        let content = ResourceContentRequirement {
            identity: ResourceSemanticIdentity::from_digest(identity),
            version: ResourceVersionIdentity::from_digest(identity),
            content_profile: kind_id(RYAN_CONTENT_PROFILE),
            maximum_bytes: 128 * 1024 * 1024,
            maximum_items: 5,
            retention: ResourceRetention::Boot,
            sharing: ResourceSharing::ImmutableReadMany,
            access: ResourceAccessMode::ReadPublished,
            generation_slots: 1,
            reader_leases: 1,
            publication_slots: 0,
            sensitive: false,
        };
        let offer = if reply_events {
            ryan_reply_streaming_offer(content.clone())
        } else {
            ryan_streaming_offer(content.clone())
        };
        let mut pool = resource_offer("pool/ryan-native-voice", RYAN_RESOURCE_CLASS, 1);
        pool.content = Some(ResourceContentOffer {
            contract: content,
            owner_host: host.host_id.clone(),
            owner_boot: host.boot_id.clone(),
            base_id: "base/ryan-native-voice".into(),
            residence_profile: kind_id("std/ryan-native-files@1"),
        });
        let grant = authority_grant(
            grant_id,
            &offer.authority_requirements[0],
            host.host_id.clone(),
            host.boot_id.clone(),
            offer.capability_id,
        );
        Ok(Self {
            worker,
            pronunciation_library,
            reference_frontend: Mutex::new(None),
            phonemizer_config: config,
            resource,
            profile,
            backing,
            worker_digest,
            pronunciation_digest,
            pool,
            grant,
            generation: host.offer_generation,
            reply_events,
            image_lease: None,
        })
    }

    #[cfg(feature = "native-model-backing")]
    pub(crate) fn from_checked_image(
        host: &crate::StdHostConfig,
        selection: conduit_host_hosted::ryan_initialization::CheckedRyanInitialization,
        reply_events: bool,
    ) -> Result<Self, String> {
        use std::io::Read;
        let mut config = Vec::new();
        std::fs::File::open(&selection.config)
            .and_then(|file| {
                file.take(super::phonemizer::CONFIG_BYTES as u64 + 1)
                    .read_to_end(&mut config)
            })
            .map_err(|error| format!("read checked Ryan configuration: {error}"))?;
        if config.len() > super::phonemizer::CONFIG_BYTES {
            return Err("checked Ryan configuration exceeds its finite input".into());
        }
        let mut digest = [0; 32];
        for (slot, pair) in digest
            .iter_mut()
            .zip(selection.content_sha256.as_bytes().chunks_exact(2))
        {
            let text = std::str::from_utf8(pair).map_err(|_| "Ryan digest is malformed")?;
            *slot = u8::from_str_radix(text, 16).map_err(|_| "Ryan digest is malformed")?;
        }
        Self::prepare_local_mode(
            host,
            selection.worker,
            selection.pronunciation_library,
            config,
            &selection.checkpoint,
            selection.runtime_library,
            "grant/installed-ryan",
            Some(digest),
            selection.maximum_calls,
            selection.private_backing_bytes,
            reply_events,
        )
    }

    pub(crate) fn selected_offers(&self) -> [CapabilityOffer; 2] {
        let content = self
            .pool
            .content
            .as_ref()
            .expect("prepared voice content")
            .contract
            .clone();
        if self.reply_events {
            [
                ryan_reply_streaming_offer(content),
                generated_reply_events_commit_offer(),
            ]
        } else {
            [
                ryan_streaming_offer(content),
                generated_reply_commit_offer(),
            ]
        }
    }

    #[cfg(feature = "native-model-backing")]
    pub(crate) fn bind_image_base(
        &mut self,
        base: &str,
        lease: crate::kernel_preparation::ImageMemoryLease,
    ) -> ResourceOffer {
        self.image_lease = Some(lease);
        self.pool
            .content
            .as_mut()
            .expect("prepared voice content")
            .base_id = base.into();
        self.pool.clone()
    }

    pub(crate) fn uses_image_backing(
        &self,
        ledger: &crate::kernel_preparation::KernelResourceLedger,
    ) -> bool {
        self.image_lease
            .as_ref()
            .is_some_and(|lease| ledger.require_input_memory_owner(lease).is_ok())
    }

    pub fn authority_grant(&self) -> &AuthorityGrant {
        &self.grant
    }

    pub(crate) fn matches_host_offer(&self, host: &HostAdvertisement) -> bool {
        self.grant.host_id == host.host_id
            && self.grant.boot_id == host.boot_id
            && self.generation == host.offer_generation
    }

    pub(crate) fn retain_for_offer_generation(&mut self, next: OfferGeneration) {
        self.generation = next;
    }

    pub(crate) fn start(
        &self,
        placement: &PlannedGear,
        clock: u64,
    ) -> Result<PreparedRyanStream, String> {
        self.start_at(placement, clock, 0)
    }

    pub(crate) fn start_at(
        &self,
        placement: &PlannedGear,
        clock: u64,
        origin_frame: u64,
    ) -> Result<PreparedRyanStream, String> {
        self.validate_session(placement)?;
        let frontend = {
            let mut prepared = self
                .reference_frontend
                .lock()
                .map_err(|_| "Ryan phonemizer is unavailable")?;
            if prepared.is_none() {
                *prepared = Some(
                    RyanSpeechFrontend::prepare(
                        &self.pronunciation_library,
                        &self.phonemizer_config,
                    )
                    .map_err(refusal)?,
                );
            }
            prepared
                .as_ref()
                .expect("initialized reference phonemizer")
                .clone()
        };
        let worker = PreparedNativeSpeech::prepare_at(
            &self.worker,
            self.profile.clone(),
            self.backing,
            &self.resource,
            clock,
            origin_frame,
        )
        .map_err(refusal)?;
        PreparedRyanStream::prepare(frontend, worker, placement, Duration::from_secs(15))
            .map_err(|error| format!("prepare Ryan stream: {error:?}"))
    }
    pub(crate) fn start_funded(
        &self,
        placement: &PlannedGear,
        clock: u64,
        ledger: &crate::kernel_preparation::KernelResourceLedger,
    ) -> Result<PreparedRyanStream, String> {
        self.validate_session(placement)?;
        let backing = PreparedNativeSpeech::reserve_backing(ledger, self.backing)?;
        let phonemizer = super::supervisor::phonemizer::PreparedPhonemizer::prepare(
            &self.worker,
            &self.pronunciation_library,
            &self.phonemizer_config,
            ledger,
        )?;
        let worker = PreparedNativeSpeech::prepare_reserved(
            &self.worker,
            self.profile.clone(),
            &self.resource,
            clock,
            0,
            backing,
        )?;
        PreparedRyanStream::prepare_with_phonemizer(
            phonemizer,
            worker,
            placement,
            Duration::from_secs(15),
        )
        .map_err(|error| format!("prepare funded Ryan stream: {error:?}"))
    }

    fn validate_session(&self, placement: &PlannedGear) -> Result<(), String> {
        crate::installed_std::speech_synthesis_back::validate(placement)?;
        let limits =
            crate::hosted_speech_synthesis::streaming::StreamLimits::from_placement(placement)
                .map_err(|error| error.to_string())?;
        if limits.maximum_segments * limits.maximum_replies > u32::from(self.profile.maximum_calls)
        {
            return Err("Ryan plan exceeds the attached worker call reservation".into());
        }
        let [resource] = placement.resources.as_slice() else {
            return Err("missing Ryan voice resource".into());
        };
        let [authority] = placement.authority.as_slice() else {
            return Err("missing Ryan authority".into());
        };
        if placement.host_id != self.grant.host_id
            || placement.boot_id != self.grant.boot_id
            || placement.offer_generation != self.generation
            || placement.capability_id != self.grant.capability_id
            || authority.grant_id != self.grant.grant_id
            || resource.pool_id != self.pool.pool_id
            || resource.content != self.pool.content
            || file_digest(&self.worker).map_err(refusal)? != self.worker_digest
            || file_digest(&self.pronunciation_library).map_err(refusal)?
                != self.pronunciation_digest
        {
            return Err("Ryan provider differs from the selected worker or voice custody".into());
        }
        Ok(())
    }
}

fn host_configuration(host: &HostAdvertisement) -> crate::StdHostConfig {
    crate::StdHostConfig {
        host_id: host.host_id.clone(),
        boot_id: host.boot_id.clone(),
        offer_generation: host.offer_generation,
    }
}

fn refusal(error: super::NativeBackingRefusal) -> String {
    format!("Ryan provider admission: {error:?}")
}

impl crate::StdHost {
    pub fn attach_ryan_body_voice(&mut self, provider: RyanBodyProvider) -> Result<(), String> {
        self.kernel_resources.require_reference_reconfiguration()?;
        if !self.kernel_resources.is_idle()
            || self.ryan_body_voice.is_some()
            || !provider.matches_host_offer(&self.advertisement)
        {
            return Err("Ryan provider cannot attach to this Host Boot".into());
        }
        let mut advertisement = self.advertisement.clone();
        advertisement.resources.push(provider.pool.clone());
        let [offer, commit] = provider.selected_offers();
        advertisement
            .capabilities
            .retain(|current| current.kind_id != offer.kind_id);
        advertisement.capabilities.extend([offer, commit]);
        advertisement.resources.sort();
        crate::normalize_capability_offers(&mut advertisement.capabilities)?;
        let ledger = self.kernel_resources.replacement_for(&advertisement)?;
        self.advertisement = advertisement;
        self.kernel_resources = ledger;
        self.ryan_body_voice = Some(provider);
        Ok(())
    }
}
impl crate::StdHost {
    /// Disclose the already initialized provider's exact current authority.
    pub fn selected_ryan_body_grant(&self) -> Result<conduit_core::AuthorityGrant, String> {
        let grant = self
            .ryan_body_voice
            .as_ref()
            .ok_or("selected Ryan voice is unavailable")?
            .authority_grant();
        let current = self.advertisement();
        if grant.host_id != current.host_id || grant.boot_id != current.boot_id {
            return Err("selected Ryan voice grant is stale".into());
        }
        Ok(grant.clone())
    }
}
