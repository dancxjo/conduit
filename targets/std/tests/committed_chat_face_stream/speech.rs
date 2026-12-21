//! Repository proof equipment for exact spoken Mask artifact custody.
use super::*;
use conduit_language::{
    LanguageCoverage, LanguageExternalIdentity, LanguageId, LanguageMappingDeclaration,
    LanguageRequest, LanguageVarietyPolicy,
};
use conduit_std_host::{
    hosted_audio::{
        discover_alsa_playback, ExplicitPlaybackAuthorization, HostedPlaybackSelection,
    },
    hosted_wav_artifact::WavArtifactSelection,
    spoken_face_mask::{
        SpokenBatchDelivery, SpokenFaceRefusal, SpokenFaceSession, SpokenTurnOutcome,
    },
    spoken_face_stream_execution::{
        execute_spoken_batch_on_attached_artifact_host, execute_spoken_batch_on_attached_host,
    },
};

pub(super) fn selected_speech_provider() -> EspeakDiscovery {
    let required = |key| std::path::PathBuf::from(std::env::var_os(key).expect(key));
    match (
        std::env::var_os("CONDUIT_PROOF_RYAN_PYTHON"),
        std::env::var_os("CONDUIT_PROOF_RYAN_RUNTIME"),
    ) {
        (Some(python), Some(runtime)) => {
            return EspeakDiscovery::inspect_ryan(
                std::path::Path::new(&python),
                std::path::Path::new(&runtime),
            )
            .unwrap()
            .declare_ryan_english()
            .unwrap();
        }
        (None, None) => {}
        _ => panic!("select both CONDUIT_PROOF_RYAN_PYTHON and CONDUIT_PROOF_RYAN_RUNTIME"),
    }
    let discovery = EspeakDiscovery::inspect(
        &required("CONDUIT_PROOF_ESPEAK"),
        &required("CONDUIT_PROOF_ESPEAK_DATA"),
        "en-us",
        &[required("CONDUIT_PROOF_ESPEAK_ENGINE")],
    )
    .unwrap();
    declare_espeak_english(discovery)
}

fn declare_espeak_english(discovery: EspeakDiscovery) -> EspeakDiscovery {
    use conduit_plot::rust_binding::BoundedSequence;
    let language = LanguageId::new("language/english".into()).unwrap();
    let identity = discovery.provider_identity();
    let mapping = LanguageMappingDeclaration::new(
        LanguageExternalIdentity::new(identity.clone(), "en-us".into()).unwrap(),
        language.clone(),
        None,
    )
    .unwrap();
    let coverage = LanguageCoverage::new(
        identity,
        BoundedSequence::try_from_iter([language.clone()]).unwrap(),
        BoundedSequence::try_from_iter([mapping]).unwrap(),
        "proof/english@1".into(),
        BoundedSequence::try_from_iter([]).unwrap(),
        false,
    )
    .unwrap();
    discovery.declare_language_coverage(coverage).unwrap()
}

pub(super) struct SpokenProof {
    session: Option<SpokenFaceSession>,
    speech_host: StdHost,
    language: LanguageRequest,
    speaker: Option<(HostedPlaybackSelection, ExplicitPlaybackAuthorization)>,
}

impl SpokenProof {
    pub(super) fn new(discovery: EspeakDiscovery, artifacts: &std::path::Path) -> Self {
        Self::prepare(discovery, Some(artifacts))
    }

    pub(super) fn selected_speaker(discovery: EspeakDiscovery) -> Self {
        Self::prepare(discovery, None)
    }

    fn prepare(discovery: EspeakDiscovery, artifacts: Option<&std::path::Path>) -> Self {
        let language = LanguageId::new("language/english".into()).unwrap();
        let mut boot_nonce = [0; 16];
        getrandom::fill(&mut boot_nonce).expect("fresh speech proof Boot identity");
        let config = StdHostConfig {
            host_id: "proof/spoken-chat-mask".into(),
            boot_id: format!(
                "proof/spoken-chat-mask-boot/{:032x}",
                u128::from_be_bytes(boot_nonce)
            )
            .into(),
            offer_generation: OfferGeneration(1),
        };
        let adapter = discovery
            .initialize(
                config.host_id.clone(),
                config.boot_id.clone(),
                config.offer_generation,
                "grant/proof/spoken-chat".into(),
                Duration::from_secs(10),
            )
            .unwrap();
        let composition = StdHostComposition::minimal().with_text();
        let (speech_host, speaker) = if let Some(root) = artifacts {
            let artifact = WavArtifactSelection::per_play_root(
                root,
                config.boot_id.clone(),
                config.offer_generation,
            )
            .unwrap();
            let mut host = StdHost::new_with_composition(config, composition);
            host.attach_espeak_speech_and_wav_artifact(adapter, artifact)
                .unwrap();
            (host, None)
        } else {
            let card = std::env::var("CONDUIT_PROOF_ALSA_CARD").expect("select an exact ALSA card");
            let device = std::env::var("CONDUIT_PROOF_ALSA_DEVICE")
                .expect("select an exact ALSA device")
                .parse::<u16>()
                .unwrap();
            let observed = discover_alsa_playback()
                .unwrap()
                .into_iter()
                .find(|item| item.card_id == card && item.device == device)
                .expect("explicit speaker was not discovered");
            let selected = HostedPlaybackSelection::from_observation(
                observed,
                config.boot_id.clone(),
                config.offer_generation,
            )
            .with_bounded_speech_queue();
            let mut host =
                StdHost::new_with_playback(config, composition, selected.clone()).unwrap();
            host.attach_espeak_speech_for_selected_playback(adapter)
                .unwrap();
            let authorization =
                ExplicitPlaybackAuthorization::new("grant/proof/selected-speaker").unwrap();
            (host, Some((selected, authorization)))
        };
        Self {
            session: None,
            speech_host,
            speaker,
            language: LanguageRequest::new(
                language,
                None,
                LanguageVarietyPolicy::LanguageSufficient,
            )
            .unwrap(),
        }
    }

    pub(super) fn produce(
        &mut self,
        face: &Face,
        position: ChatReplyPosition,
        text: &str,
    ) -> Result<u32, String> {
        let show = face_fixture::available_mask_show(face);
        let session = match &mut self.session {
            Some(session) => {
                session
                    .refresh_silently(face.clone(), show.clone())
                    .map_err(|why| format!("refresh spoken Mask: {why:?}"))?;
                session
            }
            slot @ None => slot.insert(
                SpokenFaceSession::new(face.clone(), show.clone())
                    .map_err(|why| format!("prepare spoken Mask: {why:?}"))?,
            ),
        };
        if position.index > 0 {
            assert_eq!(
                session.begin_body_reply(
                    face,
                    &show,
                    ChatReplyPosition {
                        turn: position.turn,
                        index: position.index - 1,
                    }
                ),
                Err(SpokenFaceRefusal::ChatReplyOutOfOrder)
            );
        }
        let begun = session
            .begin_next_body_reply(face, &show)
            .map_err(|why| format!("begin Body reply: {why:?}"))?;
        assert_eq!(begun, Some(position));
        let batch = session
            .next_batch()
            .map_err(|why| format!("read Body reply: {why:?}"))?
            .ok_or("spoken Mask did not produce a batch")?;
        let [packet] = batch.segments.as_slice() else {
            return Err("expected one exact reply sentence".into());
        };
        assert_eq!(&packet.segment.text, text);
        assert_eq!(packet.chat_reply, Some(position));
        let control = RunControl::default();
        let delivery = if let Some((selection, authorization)) = &self.speaker {
            let execution = execute_spoken_batch_on_attached_host(
                face,
                &show,
                &batch,
                &self.language,
                selection,
                authorization,
                &control,
                &mut self.speech_host,
            )
            .map_err(|why| format!("play selected speaker: {why:?}"))?;
            let report = &execution.playback;
            println!(
                "selected speaker reply {position:?}, plan {}, play {}, frames {}, first commit {:?} us, reported underruns {}, text digest {}, PCM digest {}",
                execution.playback_plan_id,
                execution.playback_play_id,
                report.metrics.frames_committed,
                report.metrics.first_commit_micros,
                report.metrics.underruns,
                execution.source_segments_sha256,
                report.committed_pcm_sha256,
            );
            execution.delivery()
        } else {
            let execution = execute_spoken_batch_on_attached_artifact_host(
                face,
                &show,
                &batch,
                &self.language,
                &control,
                &mut self.speech_host,
            )
            .map_err(|why| format!("produce spoken PCM: {why:?}"))?;
            SpokenBatchDelivery::Completed(execution.receipt)
        };
        let receipt = session
            .acknowledge_batch(delivery)
            .map_err(|why| format!("acknowledge spoken PCM: {why:?}"))?
            .ok_or("spoken Mask did not complete the reply segment")?;
        assert_eq!(receipt.chat_reply, Some(position));
        assert_eq!(receipt.outcome, SpokenTurnOutcome::Completed);
        let pcm_bytes = u32::try_from(receipt.produced_pcm_bytes).unwrap();
        assert!(pcm_bytes > 0);
        Ok(pcm_bytes)
    }
}
