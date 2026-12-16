//! Language requests retained per exact prepared recognition gear, before play.
use conduit_core::PlanFragment;
use conduit_language::LanguageRequest;

pub(super) struct WhisperLanguages(Vec<Option<PreparedWhisperLanguage>>);

pub(super) struct PreparedWhisperLanguage {
    request: LanguageRequest,
    coverage: PreparedCoverage,
}

enum PreparedCoverage {
    OneShot(conduit_language::LanguageCoverage),
    Windows([u8; 32]),
}

impl PreparedWhisperLanguage {
    pub(super) fn for_windows(
        &self,
        adapter: &crate::hosted_speech_recognition::WhisperSpeechAdapter,
    ) -> Result<&LanguageRequest, String> {
        let PreparedCoverage::Windows(digest) = &self.coverage else {
            return Err("Whisper window has no prepared provider declaration".into());
        };
        adapter
            .validate_window_coverage_digest(*digest)
            .map_err(|error| format!("Whisper window Language: {error:?}"))?;
        Ok(&self.request)
    }
}

impl WhisperLanguages {
    pub(super) fn window_backing_bytes(fragment: &PlanFragment) -> Result<usize, String> {
        let mut windows = fragment.placements.iter().filter(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION
        });
        let Some(placement) = windows.next() else {
            return Ok(0);
        };
        if windows.next().is_some() {
            return Err("one fragment admits one Whisper window worker".into());
        }
        let request = crate::hosted_language::request_bytes(placement)
            .map_err(|error| format!("Whisper window Language: {error:?}"))?;
        let request_bytes = conduit_language::language_request_backing_bytes(request)
            .map_err(|error| format!("Whisper window Language backing: {error:?}"))?;
        fragment
            .placements
            .len()
            .checked_mul(core::mem::size_of::<Option<PreparedWhisperLanguage>>())
            .and_then(|bytes| bytes.checked_add(request_bytes))
            .ok_or_else(|| "Whisper window Language backing overflow".into())
    }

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
            let (request, coverage) = if placement.kind_id.as_str()
                == conduit_tongues::SPEECH_RECOGNIZE_WINDOWS_KIND
            {
                use sha2::{Digest, Sha256};
                let bytes = crate::hosted_language::request_bytes(placement)
                    .map_err(|error| format!("Whisper window Language: {error:?}"))?;
                let request = conduit_language::decode_language_request(bytes)
                    .map_err(|error| format!("Whisper window Language: {error:?}"))?;
                let [declaration] = placement.realization_properties.as_slice() else {
                    return Err("Whisper window needs one provider Language declaration".into());
                };
                (
                    request,
                    PreparedCoverage::Windows(Sha256::digest(declaration.canonical_value()).into()),
                )
            } else {
                let request = crate::hosted_language::admit(placement)
                    .map_err(|error| format!("recognition Language preparation: {error:?}"))?;
                let coverage = crate::hosted_language::coverage(placement)
                    .map_err(|error| format!("recognition declaration preparation: {error:?}"))?;
                (request, PreparedCoverage::OneShot(coverage))
            };
            *slot = Some(PreparedWhisperLanguage { request, coverage });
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

pub(super) fn execute(
    adapter: Option<&mut crate::hosted_speech_recognition::WhisperSpeechAdapter>,
    language: &PreparedWhisperLanguage,
    contract: &str,
    input: &[u8],
    cancelled: impl FnMut() -> bool,
) -> Result<Vec<u8>, crate::hosted_speech_recognition::WhisperFailure> {
    let adapter =
        adapter.ok_or(crate::hosted_speech_recognition::WhisperFailure::MissingProvider)?;
    let PreparedCoverage::OneShot(coverage) = &language.coverage else {
        return Err(crate::hosted_speech_recognition::WhisperFailure::MissingProvider);
    };
    adapter.validate_language_declaration(coverage)?;
    if contract == conduit_std_offers::WHISPER_CLIP_SPEECH_OPERATION {
        super::whisper_speech_back::execute_clip(Some(adapter), input, &language.request, cancelled)
    } else {
        super::whisper_speech_back::execute(Some(adapter), input, &language.request, cancelled)
    }
}
