//! Explicit, boot-scoped hosted PCM playback discovery and realization.
//!
//! Discovery never opens a PCM handle. A selected observation becomes a host
//! resource offer; an independent authority grant is still required before a
//! Plan can carry the playback operation.

mod alsa_aplay;
mod base_registration;
mod bounded_pipe;
mod discovery;
mod discovery_rows;
mod executable_identity;
#[cfg(any(test, feature = "playback-fixture"))]
mod fake;
mod playback_identity;
mod proof;
mod reply_frame_progress;
mod selected_identity;
mod selected_speaker;
mod staged;
pub(crate) mod startup_chime;
mod startup_chime_host;
#[cfg(test)]
pub(crate) use fake::FakePlaybackBehavior;

pub use alsa_aplay::{
    AlsaAplaySession, PlaybackFailure, PlaybackLifecycle, PlaybackMetrics, PlaybackReport,
};
pub use conduit_audio::ReplyPlaybackCompletion;
pub use reply_frame_progress::ReplyFrameProgress;
pub use discovery::{discover_alsa_playback, AlsaPlaybackObservation, PlaybackDiscoveryError};
pub use proof::{run_playback_proof, ExplicitPlaybackAuthorization, PlaybackProofReceipt};

use conduit_core::{
    BootId, CapabilityId, HostId, OfferGeneration, RealizationAdvertisement,
    RealizationCharacteristic, ResourceHealth, ResourceObservation, ResourcePoolId, SignId,
};

pub const SAMPLE_RATE_HZ: u32 = 48_000;
pub const CHANNELS: u8 = 2;
pub const PERIOD_FRAMES: u16 = conduit_semantic_catalog::AUDIO_PLAY_ALSA_PERIOD_FRAMES;
pub const BUFFER_FRAMES: u16 = conduit_semantic_catalog::AUDIO_PLAY_ALSA_BUFFER_FRAMES;
const REPLY_BUFFER_FRAMES: u16 = 24_000;
pub const SOURCE_CLOCK_ID: u64 = 1;
pub const SPOKEN_QUEUE_FRAMES: u32 = 96_000;
pub const SPOKEN_START_FRAMES: u32 = 60_000;
/// In-flight storage remains finite and independent of total Play work.
pub const SPOKEN_QUEUE_BLOCKS: usize = 3_072;
pub const SPOKEN_QUEUE_BYTES: u32 = staged::SPOKEN_QUEUE_STORAGE_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlaybackDeliveryMode {
    Direct,
    BoundedSpeech,
}

/// Exact PCM profile of the reviewed direct ALSA hardware adapter. Device
/// presence, identity, and authority remain fresh observation facts.
pub fn compatibility_profile() -> conduit_semantic_catalog::SoundCompatibilityProfile {
    use conduit_semantic_catalog::*;
    SoundCompatibilityProfile {
        profile_id: conduit_std_offers::AUDIO_PLAY_ALSA_HW_PROFILE.into(),
        seam: SoundSeam::PcmPlayback,
        minimum_pitch_millihertz: 0,
        maximum_pitch_millihertz: 0,
        maximum_polyphony: 0,
        maximum_events_per_second: 0,
        preserves_velocity: false,
        preserves_sustain: false,
        preserves_pitch_bend: false,
        maximum_pitch_bend_range_microcents: 0,
        preserves_modulation: false,
        accepts_microtonal_pitch: false,
        supports_subtractive_filter: false,
        pcm: Some(PcmCompatibilityProfile {
            representation: conduit_audio::PcmSampleRepresentation::Signed16LittleEndian,
            sample_rate_hz: SAMPLE_RATE_HZ,
            layout: conduit_audio::PcmChannelLayout::StereoLeftRight,
            maximum_frames_per_block: PERIOD_FRAMES,
            maximum_frame_bytes: AUDIO_PLAY_ALSA_PERIOD_FRAMES as u32 * AUDIO_PLAY_ALSA_FRAME_BYTES,
        }),
    }
}

/// One user-selected discovery result. The constructor is deliberately fed by
/// a current observation rather than an ambient default-device lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostedPlaybackSelection {
    pub observation: AlsaPlaybackObservation,
    pub boot_id: BootId,
    pub offer_generation: OfferGeneration,
    delivery_mode: PlaybackDeliveryMode,
    executable_sha256: Option<[u8; 32]>,
    source_base_id: Option<String>,
    #[cfg(any(test, feature = "playback-fixture"))]
    fake_behavior: Option<fake::FakePlaybackBehavior>,
}

impl HostedPlaybackSelection {
    /// Physical endpoint identity remains separate from its logical Source Base.
    pub fn same_physical_selection(&self, other: &Self) -> bool {
        self.observation == other.observation
            && self.boot_id == other.boot_id
            && self.offer_generation == other.offer_generation
            && self.delivery_mode == other.delivery_mode
            && self.executable_sha256 == other.executable_sha256
    }
    pub fn from_observation(
        observation: AlsaPlaybackObservation,
        boot_id: BootId,
        offer_generation: OfferGeneration,
    ) -> Self {
        Self {
            observation,
            boot_id,
            offer_generation,
            delivery_mode: PlaybackDeliveryMode::Direct,
            executable_sha256: None,
            source_base_id: None,
            #[cfg(any(test, feature = "playback-fixture"))]
            fake_behavior: None,
        }
    }

    /// A selected two-second PCM queue with a finite 1.25-second startup lead.
    /// The queue is prepared before Play; full queues apply Host Call pressure.
    pub fn with_bounded_speech_queue(mut self) -> Self {
        self.delivery_mode = PlaybackDeliveryMode::BoundedSpeech;
        self
    }

    pub fn pool_id(&self) -> ResourcePoolId {
        ResourcePoolId::from(playback_identity::endpoint(self, "std/audio/alsa/"))
    }

    pub fn alsa_target(&self) -> String {
        playback_identity::alsa_target(self)
    }

    pub fn resource_observation(&self, host_id: HostId, sign_id: SignId) -> ResourceObservation {
        ResourceObservation {
            host_id,
            boot_id: self.boot_id.clone(),
            offer_generation: self.offer_generation,
            pool_id: self.pool_id(),
            class_id: conduit_core::ResourceClassId::from(
                conduit_std_offers::AUDIO_PLAYBACK_RESOURCE_CLASS,
            ),
            health: ResourceHealth::Ready,
            unreserved_units: 1,
            utilized_units: 0,
            sign_id,
        }
    }

    pub fn realization_advertisement(&self, host_id: HostId) -> RealizationAdvertisement {
        use conduit_semantic_catalog::*;
        let profile = compatibility_profile();
        let mut characteristics = sound_profile_characteristics(&profile);
        characteristics.extend([
            count(AUDIO_PERIOD_FRAMES_CHARACTERISTIC, u64::from(PERIOD_FRAMES)),
            count(AUDIO_BUFFER_FRAMES_CHARACTERISTIC, u64::from(BUFFER_FRAMES)),
            count(
                AUDIO_MAXIMUM_BLOCKS_CHARACTERISTIC,
                u64::from(AUDIO_PLAY_ALSA_MAXIMUM_BLOCKS),
            ),
            count(AUDIO_SOURCE_CLOCK_ID_CHARACTERISTIC, SOURCE_CLOCK_ID),
            label(
                AUDIO_DEVICE_CLOCK_CHARACTERISTIC,
                &format!("alsa-hw:{}/playback", self.pool_id().as_str()),
            ),
            label(
                AUDIO_PLAYBACK_RESOURCE_CHARACTERISTIC,
                self.pool_id().as_str(),
            ),
            label(
                AUDIO_BACKEND_CHARACTERISTIC,
                match self.delivery_mode {
                    PlaybackDeliveryMode::Direct => "alsa-aplay-direct-hw@1",
                    PlaybackDeliveryMode::BoundedSpeech => "alsa-aplay-bounded-speech@1",
                },
            ),
            label(
                AUDIO_STARTUP_POLICY_CHARACTERISTIC,
                match self.delivery_mode {
                    PlaybackDeliveryMode::Direct => "start-on-first-committed-frame",
                    PlaybackDeliveryMode::BoundedSpeech => {
                        "start-after-60000-queued-frames-or-input-close"
                    }
                },
            ),
            label(
                AUDIO_DRAIN_POLICY_CHARACTERISTIC,
                "drain-on-input-close-stop-on-cancel",
            ),
            label(
                AUDIO_TIMING_CLASS_CHARACTERISTIC,
                "hosted-best-effort-measured",
            ),
            count(
                AUDIO_CONTROLLED_STAGING_BYTES_CHARACTERISTIC,
                match self.delivery_mode {
                    PlaybackDeliveryMode::Direct => 0,
                    PlaybackDeliveryMode::BoundedSpeech => u64::from(SPOKEN_QUEUE_BYTES),
                },
            ),
        ]);
        characteristics.sort();
        RealizationAdvertisement {
            host_id,
            boot_id: self.boot_id.clone(),
            offer_generation: self.offer_generation,
            capability_id: CapabilityId::from("audio-play-alsa-hw"),
            characteristics,
        }
    }

    pub(crate) fn standing_preparation_bytes(&self) -> Result<usize, String> {
        if !self.supports_continuous_playback() || !cfg!(conduit_prepared_process_layout) {
            return Err("standing playback needs a prepared direct speaker".into());
        }
        startup_chime::layout::preparation_bytes_for_playback(self, true)?
            .checked_add(core::mem::size_of::<selected_speaker::PreparedAplayStart>())
            .ok_or_else(|| "prepared standing speaker backing overflow".into())
    }

    pub(crate) fn supports_continuous_playback(&self) -> bool {
        self.delivery_mode == PlaybackDeliveryMode::Direct
    }

    pub fn continuous_realization_advertisement(
        &self,
        host_id: HostId,
    ) -> Option<RealizationAdvertisement> {
        if !self.supports_continuous_playback() {
            return None;
        }
        let mut advertisement = self.realization_advertisement(host_id);
        advertisement.capability_id =
            CapabilityId::from(conduit_std_offers::AUDIO_CONTINUOUS_PLAY_ALSA_CAPABILITY);
        advertisement.characteristics.retain(|entry| {
            entry.definition.characteristic_id.as_str()
                != conduit_semantic_catalog::AUDIO_MAXIMUM_BLOCKS_CHARACTERISTIC
        });
        Some(advertisement)
    }

    pub fn observed_reply_realization_advertisement(
        &self,
        host_id: HostId,
    ) -> Option<RealizationAdvertisement> {
        let mut advertisement = self.reply_realization_advertisement(host_id)?;
        advertisement.capability_id =
            CapabilityId::from(conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_CAPABILITY);
        Some(advertisement)
    }

    pub fn reply_realization_advertisement(
        &self,
        host_id: HostId,
    ) -> Option<RealizationAdvertisement> {
        let mut advertisement = self.continuous_realization_advertisement(host_id)?;
        use conduit_semantic_catalog::*;
        advertisement.capability_id = CapabilityId::from("audio-play-pcm-replies");
        for characteristic in &mut advertisement.characteristics {
            match characteristic.definition.characteristic_id.as_str() {
                AUDIO_MAXIMUM_FRAMES_CHARACTERISTIC => {
                    *characteristic = count(
                        AUDIO_MAXIMUM_FRAMES_CHARACTERISTIC,
                        u64::from(AUDIO_PLAY_REPLY_ALSA_MAXIMUM_FRAMES),
                    );
                }
                AUDIO_MAXIMUM_FRAME_BYTES_CHARACTERISTIC => {
                    *characteristic = count(
                        AUDIO_MAXIMUM_FRAME_BYTES_CHARACTERISTIC,
                        u64::from(AUDIO_PLAY_REPLY_ALSA_MAXIMUM_FRAMES)
                            * u64::from(AUDIO_PLAY_ALSA_FRAME_BYTES),
                    );
                }
                AUDIO_BUFFER_FRAMES_CHARACTERISTIC => {
                    *characteristic = count(
                        AUDIO_BUFFER_FRAMES_CHARACTERISTIC,
                        u64::from(REPLY_BUFFER_FRAMES),
                    );
                }
                AUDIO_STARTUP_POLICY_CHARACTERISTIC => {
                    *characteristic = label(
                        AUDIO_STARTUP_POLICY_CHARACTERISTIC,
                        "start-on-hardware-buffer-fill-or-reply-close",
                    );
                }
                AUDIO_DRAIN_POLICY_CHARACTERISTIC => {
                    *characteristic = label(
                        AUDIO_DRAIN_POLICY_CHARACTERISTIC,
                        "drain-on-reply-close-stop-on-cancel",
                    );
                }
                _ => {}
            }
        }
        advertisement.characteristics.sort();
        Some(advertisement)
    }

    /// Select the in-process PCM proof sink. It has no device or executable.
    #[cfg(feature = "playback-fixture")]
    pub fn deterministic_fixture(boot_id: BootId, offer_generation: OfferGeneration) -> Self {
        Self::deterministic_fake(
            AlsaPlaybackObservation {
                card_index: 0,
                card_id: "FIXTURE".into(),
                card_name: "In-process PCM fixture".into(),
                device: 0,
                device_name: "Digest sink".into(),
                base_identity: "fixture-base".into(),
            },
            boot_id,
            offer_generation,
            fake::FakePlaybackBehavior::Success,
        )
    }

    #[cfg(any(test, feature = "playback-fixture"))]
    pub(crate) fn deterministic_fake(
        observation: AlsaPlaybackObservation,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        behavior: fake::FakePlaybackBehavior,
    ) -> Self {
        Self {
            observation,
            boot_id,
            offer_generation,
            delivery_mode: PlaybackDeliveryMode::Direct,
            executable_sha256: None,
            source_base_id: None,
            fake_behavior: Some(behavior),
        }
    }
}

fn count(id: &str, value: u64) -> RealizationCharacteristic {
    conduit_core::stable_realization_quantity(
        id,
        id,
        "Stable reviewed audio realization quantity.",
        conduit_semantic_catalog::sound_characteristic_unit(id),
        u64::MAX,
        value,
    )
}

fn label(id: &str, value: &str) -> RealizationCharacteristic {
    conduit_core::stable_realization_category(
        id,
        id,
        "Stable reviewed audio realization category.",
        vec![value.into()],
        false,
        value,
    )
}

pub(crate) enum PlaybackSession {
    Alsa(AlsaAplaySession),
    #[cfg(any(test, feature = "playback-fixture"))]
    Fake(fake::FakePlaybackSession),
    Staged(staged::StagedPlaybackSession),
}

impl PlaybackSession {
    pub(crate) fn resolved(
        selection: HostedPlaybackSelection,
        reply: bool,
    ) -> Result<Self, String> {
        if selection.delivery_mode == PlaybackDeliveryMode::BoundedSpeech {
            return staged::StagedPlaybackSession::prepare(selection).map(Self::Staged);
        }
        #[cfg(any(test, feature = "playback-fixture"))]
        if selection.fake_behavior.is_some() {
            return Ok(Self::resolved_direct(selection));
        }
        if selection.executable_digest().is_some() && cfg!(conduit_prepared_process_layout) {
            return AlsaAplaySession::resolved_checked(selection, reply).map(Self::Alsa);
        }
        Ok(Self::resolved_direct(selection))
    }

    fn resolved_direct(selection: HostedPlaybackSelection) -> Self {
        #[cfg(any(test, feature = "playback-fixture"))]
        if let Some(behavior) = selection.fake_behavior {
            return Self::Fake(fake::FakePlaybackSession::new(selection, behavior));
        }
        Self::Alsa(AlsaAplaySession::resolved(selection))
    }

    pub(crate) fn write_frame(&mut self, encoded: &[u8]) -> Result<(), PlaybackFailure> {
        match self {
            Self::Alsa(session) => session.write_frame(encoded),
            #[cfg(any(test, feature = "playback-fixture"))]
            Self::Fake(session) => session.write_frame(encoded),
            Self::Staged(session) => session.write_frame(encoded),
        }
    }

    pub(crate) fn drain(&mut self) -> Result<(), PlaybackFailure> {
        match self {
            Self::Alsa(session) => session.drain(),
            #[cfg(any(test, feature = "playback-fixture"))]
            Self::Fake(session) => session.drain(),
            Self::Staged(session) => session.drain(),
        }
    }

    pub(crate) fn stop(&mut self) -> Result<(), PlaybackFailure> {
        match self {
            Self::Alsa(session) => session.stop(),
            #[cfg(any(test, feature = "playback-fixture"))]
            Self::Fake(session) => session.stop(),
            Self::Staged(session) => session.stop(),
        }
    }

    pub(crate) fn lifecycle(&self) -> PlaybackLifecycle {
        match self {
            Self::Alsa(session) => session.lifecycle(),
            #[cfg(any(test, feature = "playback-fixture"))]
            Self::Fake(session) => session.lifecycle(),
            Self::Staged(session) => session.lifecycle(),
        }
    }

    pub(crate) fn report(&self) -> PlaybackReport {
        match self {
            Self::Alsa(session) => session.report(),
            #[cfg(any(test, feature = "playback-fixture"))]
            Self::Fake(session) => session.report(),
            Self::Staged(session) => session.report(),
        }
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn playback_profile_is_reusable_without_claiming_a_device() {
        let profile = compatibility_profile();
        assert_eq!(
            profile.seam,
            conduit_semantic_catalog::SoundSeam::PcmPlayback
        );
        let pcm = profile.pcm.unwrap();
        assert_eq!(pcm.sample_rate_hz, SAMPLE_RATE_HZ);
        assert_eq!(pcm.maximum_frames_per_block, PERIOD_FRAMES);
    }
}
