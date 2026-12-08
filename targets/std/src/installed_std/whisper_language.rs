//! Language requests retained per exact prepared recognition gear, before play.
use conduit_core::PlanFragment;
use conduit_language::LanguageRequest;

pub(super) struct WhisperLanguages(Vec<Option<PreparedWhisperLanguage>>);

pub(super) struct PreparedWhisperLanguage {
    request: LanguageRequest,
    coverage_digest: [u8; 32],
}

impl WhisperLanguages {
    pub(super) fn prepare(
        fragment: &PlanFragment,
        identity: &conduit_plan_lowering::lowering::KernelIdentityMap,
    ) -> Result<Self, String> {
        if fragment.placements.len() > super::MAX_NODES
            || identity.placements.len() != fragment.placements.len()
        {
            return Err(
                "recognition Language preparation exceeds the admitted node profile".into(),
            );
        }
        let mut recognition = fragment
            .placements
            .iter()
            .filter(|placement| {
                matches!(
                    placement.kind_id.as_str(),
                    conduit_tongues::SPEECH_RECOGNIZE_KIND
                        | conduit_tongues::SPEECH_RECOGNIZE_CLIP_KIND
                        | conduit_tongues::SPEECH_RECOGNIZE_WINDOWS_KIND
                        | conduit_tongues::SPEECH_RECOGNIZE_COMMITTED_CLIPS_KIND
                )
            })
            .peekable();
        if recognition.peek().is_none() {
            return Ok(Self(Vec::new()));
        }
        let mut prepared = (0..identity.placements.len())
            .map(|_| None)
            .collect::<Vec<_>>();
        for placement in recognition {
            let node = identity
                .node_for_placement(&placement.placement_id)
                .ok_or("recognition placement has no exact lowered node")?;
            let slot = prepared
                .get_mut(usize::from(node.0))
                .ok_or("recognition node exceeds the prepared Language table")?;
            if slot.is_some() {
                return Err("recognition Language node is duplicated".into());
            }
            *slot = Some(PreparedWhisperLanguage::prepare(placement)?);
        }
        Ok(Self(prepared))
    }

    pub(super) fn get(
        &self,
        node: conduit_kernel::NodeId,
    ) -> Result<&PreparedWhisperLanguage, String> {
        self.0
            .get(usize::from(node.0))
            .and_then(Option::as_ref)
            .ok_or_else(|| "recognition request has no exact prepared Language".into())
    }
}

impl PreparedWhisperLanguage {
    pub(super) fn prepare(placement: &conduit_core::PlannedGear) -> Result<Self, String> {
        let standing = matches!(
            placement.implementation_id.as_str(),
            conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION
                | conduit_std_offers::WHISPER_COMMITTED_CLIPS_IMPLEMENTATION
        );
        let (request, coverage_digest) = if standing {
            crate::hosted_language::standing_request_with_coverage_digest(placement)
        } else {
            crate::hosted_language::admit_with_coverage_digest(placement)
        }
        .map_err(|error| format!("recognition Language preparation: {error:?}"))?;
        Ok(Self {
            request,
            coverage_digest,
        })
    }

    pub(super) fn request(&self) -> &LanguageRequest {
        &self.request
    }

    pub(super) fn validate_provider(
        &self,
        adapter: &crate::hosted_speech_recognition::WhisperSpeechAdapter,
    ) -> Result<(), crate::hosted_speech_recognition::WhisperFailure> {
        adapter.validate_language_declaration(self.coverage_digest)
    }

    pub(super) fn validate_standing_provider(
        &self,
        adapter: &crate::hosted_speech_recognition::WhisperSpeechAdapter,
    ) -> Result<(), crate::hosted_speech_recognition::WhisperFailure> {
        adapter.validate_standing_language(self.coverage_digest, &self.request)
    }
}

pub(super) fn execute(
    adapter: Option<&mut crate::hosted_speech_recognition::WhisperSpeechAdapter>,
    language: &PreparedWhisperLanguage,
    contract: &str,
    input: &[u8],
    cancelled: impl FnMut() -> bool,
) -> Result<Vec<u8>, crate::hosted_speech_recognition::WhisperFailure> {
    let adapter =
        adapter.ok_or(crate::hosted_speech_recognition::WhisperFailure::MissingProvider)?;
    language.validate_provider(adapter)?;
    match contract {
        conduit_std_offers::WHISPER_CLIP_SPEECH_OPERATION => {
            super::whisper_speech_back::execute_clip(
                Some(adapter),
                input,
                &language.request,
                cancelled,
            )
        }
        _ => {
            super::whisper_speech_back::execute(Some(adapter), input, &language.request, cancelled)
        }
    }
}
