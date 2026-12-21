//! Explicitly selected Motherbrain speech output for the room fixture.

use conduit_core::{BootId, HostId, OfferGeneration};
use conduit_face::{Face, MaskShow};
use conduit_language::{
    LanguageCoverage, LanguageExternalIdentity, LanguageId, LanguageMappingDeclaration,
    LanguageRequest, LanguageVarietyPolicy,
};
use conduit_plot::rust_binding::BoundedSequence;
use conduit_std_host::{
    hosted_audio::{
        discover_alsa_playback, ExplicitPlaybackAuthorization, HostedPlaybackSelection,
    },
    hosted_speech_synthesis::EspeakDiscovery,
    spoken_face_mask::{SpokenBatch, SpokenFaceSession, SpokenTurnOutcome},
    spoken_face_stream_execution::{execute_spoken_batch_on_attached_host, SpokenPlaybackOutcome},
    RunControl, StdHost, StdHostComposition, StdHostConfig,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) struct FixtureSpeechOutput {
    host: StdHost,
    selection: HostedPlaybackSelection,
    language: LanguageRequest,
    authorization: ExplicitPlaybackAuthorization,
}

impl FixtureSpeechOutput {
    pub(super) fn prepare() -> Self {
        let observation = discover_alsa_playback()
            .unwrap()
            .into_iter()
            .find(|row| {
                row.card_id == "Device" && row.device == 0 && row.base_identity == "2-1:1.0"
            })
            .expect("fixture requires the exact Motherbrain USB speaker");
        let config = StdHostConfig {
            host_id: HostId::from("motherbrain/echo-clock-fixture"),
            boot_id: BootId::from(format!("echo-clock-fixture/{}", std::process::id())),
            offer_generation: OfferGeneration(1),
        };
        let selection = HostedPlaybackSelection::from_observation(
            observation,
            config.boot_id.clone(),
            config.offer_generation,
        )
        .with_bounded_speech_queue();
        // Use Motherbrain's installed eSpeak for this isolated playback Play.
        // The foreground recognition trial keeps its original Ryan stimulus.
        let voice = "en-us";
        let provider = EspeakDiscovery::inspect(
            Path::new("/usr/bin/espeak-ng"),
            Path::new("/usr/lib/aarch64-linux-gnu/espeak-ng-data"),
            voice,
            &[PathBuf::from(
                "/usr/lib/aarch64-linux-gnu/libespeak-ng.so.1.1.51",
            )],
        )
        .unwrap();
        let english = LanguageId::new("language/english".into()).unwrap();
        let identity = provider.provider_identity();
        let mapping = LanguageMappingDeclaration::new(
            LanguageExternalIdentity::new(identity.clone(), voice.into()).unwrap(),
            english.clone(),
            None,
        )
        .unwrap();
        let coverage = LanguageCoverage::new(
            identity,
            BoundedSequence::try_from_iter([english.clone()]).unwrap(),
            BoundedSequence::try_from_iter([mapping]).unwrap(),
            "room-fixture/english@1".into(),
            BoundedSequence::try_from_iter([]).unwrap(),
            false,
        )
        .unwrap();
        let provider = provider
            .declare_language_coverage(coverage)
            .unwrap()
            .initialize(
                config.host_id.clone(),
                config.boot_id.clone(),
                config.offer_generation,
                "grant/fixture-clock-synthesis".into(),
                Duration::from_secs(30),
            )
            .unwrap();
        let mut host = StdHost::new_with_playback(
            config,
            StdHostComposition::minimal().with_text(),
            selection.clone(),
        )
        .unwrap();
        host.attach_espeak_speech_for_selected_playback(provider)
            .unwrap();
        let authorization =
            ExplicitPlaybackAuthorization::new("grant/fixture-clock-speaker").unwrap();
        let language =
            LanguageRequest::new(english, None, LanguageVarietyPolicy::LanguageSufficient).unwrap();
        Self {
            host,
            selection,
            language,
            authorization,
        }
    }

    pub(super) fn play(
        &mut self,
        face: &Face,
        show: &MaskShow,
        reader: &mut SpokenFaceSession,
        batch: &SpokenBatch,
    ) {
        let started = Instant::now();
        let played = execute_spoken_batch_on_attached_host(
            face,
            show,
            batch,
            &self.language,
            &self.selection,
            &self.authorization,
            &RunControl::default(),
            &mut self.host,
        )
        .unwrap();
        assert_eq!(played.outcome, SpokenPlaybackOutcome::Completed);
        let terminal = reader
            .acknowledge_batch(played.delivery())
            .unwrap()
            .unwrap();
        assert_eq!(terminal.outcome, SpokenTurnOutcome::Completed);
        assert_eq!(terminal.completed_segments as usize, batch.segments.len());
        let metrics = played.playback.metrics;
        assert_eq!(metrics.underruns, 0);
        assert_eq!(terminal.produced_pcm_bytes, metrics.frames_committed * 4);
        eprintln!(
            "OVERLAP_SPEAKER_PLAY {} {} {} {} {}",
            played.playback_play_id,
            played.source_segments_sha256,
            played.playback.committed_pcm_sha256,
            metrics.frames_committed,
            started.elapsed().as_millis(),
        );
    }
}
