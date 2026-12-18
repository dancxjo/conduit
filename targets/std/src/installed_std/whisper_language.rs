//! Language requests retained per exact prepared recognition gear, before play.
use conduit_core::PlanFragment;
use conduit_language::{admit_language_coverage, LanguageCoverage, LanguageRequest};
use conduit_plot::rust_binding::NativeRustBinding;
use sha2::{Digest, Sha256};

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
            let request = crate::hosted_language::request(placement)
                .map_err(|error| format!("recognition Language preparation: {error:?}"))?;
            let property = crate::hosted_language::exact_coverage_property(placement)
                .map_err(|error| format!("recognition declaration preparation: {error:?}"))?;
            let coverage = LanguageCoverage::decode(property.canonical_value())
                .map_err(|error| format!("recognition declaration preparation: {error:?}"))?;
            admit_language_coverage(&request, Some(&coverage))
                .map_err(|error| format!("recognition Language preparation: {error:?}"))?;
            *slot = Some(PreparedWhisperLanguage {
                request,
                coverage_digest: Sha256::digest(property.canonical_value()).into(),
            });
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
    pub(super) fn begin_clip(
        &self,
        adapter: &mut crate::hosted_speech_recognition::WhisperSpeechAdapter,
        input: &[u8],
        cancelled: impl FnMut() -> bool,
    ) -> Result<
        crate::hosted_speech_recognition::RecognitionProgress,
        crate::hosted_speech_recognition::WhisperFailure,
    > {
        adapter.validate_language_declaration(self.coverage_digest)?;
        adapter.begin_clip(input, &self.request, cancelled)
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
    adapter.validate_language_declaration(language.coverage_digest)?;
    if contract == conduit_std_offers::WHISPER_CLIP_SPEECH_OPERATION {
        super::whisper_speech_back::execute_clip(Some(adapter), input, &language.request, cancelled)
    } else {
        super::whisper_speech_back::execute(Some(adapter), input, &language.request, cancelled)
    }
}
