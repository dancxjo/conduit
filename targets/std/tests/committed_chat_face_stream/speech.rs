//! Repository proof equipment for exact spoken Mask artifact custody.
use super::*;
use conduit_language::{
    LanguageCoverage, LanguageExternalIdentity, LanguageId, LanguageMappingDeclaration,
    LanguageRequest, LanguageVarietyPolicy,
};
use conduit_std_host::{
    hosted_wav_artifact::WavArtifactSelection,
    spoken_face_mask::{
        SpokenBatchDelivery, SpokenFaceRefusal, SpokenFaceSession, SpokenTurnOutcome,
    },
    spoken_face_stream_execution::execute_spoken_batch_on_attached_artifact_host,
};

pub(super) fn selected_speech_provider() -> EspeakDiscovery {
    let required = |key| std::path::PathBuf::from(std::env::var_os(key).expect(key));
    EspeakDiscovery::inspect(
        &required("CONDUIT_PROOF_ESPEAK"),
        &required("CONDUIT_PROOF_ESPEAK_DATA"),
        "en-us",
        &[required("CONDUIT_PROOF_ESPEAK_ENGINE")],
    )
    .unwrap()
}

pub(super) struct SpokenProof {
    session: Option<SpokenFaceSession>,
    speech_host: StdHost,
    language: LanguageRequest,
}

impl SpokenProof {
    pub(super) fn new(discovery: EspeakDiscovery, artifacts: &std::path::Path) -> Self {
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
        let config = StdHostConfig {
            host_id: "proof/spoken-chat-mask".into(),
            boot_id: "proof/spoken-chat-mask-boot".into(),
            offer_generation: OfferGeneration(1),
        };
        let artifact = WavArtifactSelection::per_play_root(
            artifacts,
            config.boot_id.clone(),
            config.offer_generation,
        )
        .unwrap();
        let adapter = discovery
            .declare_language_coverage(coverage)
            .unwrap()
            .initialize(
                config.host_id.clone(),
                config.boot_id.clone(),
                config.offer_generation,
                "grant/proof/spoken-chat".into(),
                Duration::from_secs(10),
            )
            .unwrap();
        let mut speech_host =
            StdHost::new_with_composition(config, StdHostComposition::minimal().with_text());
        speech_host
            .attach_espeak_speech_and_wav_artifact(adapter, artifact)
            .unwrap();
        Self {
            session: None,
            speech_host,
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
        let execution = execute_spoken_batch_on_attached_artifact_host(
            face,
            &show,
            &batch,
            &self.language,
            &RunControl::default(),
            &mut self.speech_host,
        )
        .map_err(|why| format!("produce spoken PCM: {why:?}"))?;
        let pcm_bytes = execution.receipt.pcm_bytes;
        let receipt = session
            .acknowledge_batch(SpokenBatchDelivery::Completed(execution.receipt))
            .map_err(|why| format!("acknowledge spoken PCM: {why:?}"))?
            .ok_or("spoken Mask did not complete the reply segment")?;
        assert_eq!(receipt.chat_reply, Some(position));
        assert_eq!(receipt.outcome, SpokenTurnOutcome::Completed);
        assert_eq!(receipt.produced_pcm_bytes, u64::from(pcm_bytes));
        assert!(pcm_bytes > 0);
        Ok(pcm_bytes)
    }
}
