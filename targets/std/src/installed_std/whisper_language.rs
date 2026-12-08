//! Language requests retained per exact prepared recognition gear, before play.
use conduit_core::{PlanFragment, PlannedGear};
use conduit_kernel::NodeId;
use conduit_language::LanguageRequest;

pub(super) struct WhisperLanguages(Vec<(NodeId, PreparedWhisperLanguage)>);

pub(super) struct PreparedWhisperLanguage {
    request: LanguageRequest,
    coverage_digest: [u8; 32],
}

impl WhisperLanguages {
    /// Backing for the retained table slots, separate from decoding requests.
    pub(super) fn table_backing_bytes(fragment: &PlanFragment) -> Result<usize, String> {
        recognition_placements(fragment)
            .count()
            .checked_mul(core::mem::size_of::<(NodeId, PreparedWhisperLanguage)>())
            .ok_or_else(|| "recognition Language table backing overflow".into())
    }

    pub(super) fn standing_request_backing_bytes(fragment: &PlanFragment) -> Result<usize, String> {
        recognition_placements(fragment)
            .filter(|placement| is_standing(placement))
            .try_fold(0usize, |total, placement| {
                let bytes = crate::hosted_language::request_backing_bytes(placement)
                    .map_err(|error| format!("recognition Language request backing: {error:?}"))?;
                total
                    .checked_add(bytes)
                    .ok_or_else(|| "recognition Language request backing overflow".into())
            })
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
        let recognition = recognition_placements(fragment);
        let mut prepared = Vec::with_capacity(recognition.clone().count());
        for placement in recognition {
            let node = identity
                .node_for_placement(&placement.placement_id)
                .ok_or("recognition placement has no exact lowered node")?;
            if usize::from(node.0) >= identity.placements.len() {
                return Err("recognition node exceeds the prepared Language table".into());
            }
            if prepared.iter().any(|(existing, _)| *existing == node) {
                return Err("recognition Language node is duplicated".into());
            }
            prepared.push((node, PreparedWhisperLanguage::prepare(placement)?));
        }
        prepared.sort_unstable_by_key(|(node, _)| node.0);
        Ok(Self(prepared))
    }

    #[cfg(test)]
    pub(super) fn entry_capacity(&self) -> usize {
        self.0.capacity()
    }

    pub(super) fn get(&self, node: NodeId) -> Result<&PreparedWhisperLanguage, String> {
        self.0
            .binary_search_by_key(&node.0, |(existing, _)| existing.0)
            .map(|index| &self.0[index].1)
            .map_err(|_| "recognition request has no exact prepared Language".into())
    }
}

fn recognition_placements(fragment: &PlanFragment) -> impl Iterator<Item = &PlannedGear> + Clone {
    fragment.placements.iter().filter(|placement| {
        matches!(
            placement.kind_id.as_str(),
            conduit_tongues::SPEECH_RECOGNIZE_KIND
                | conduit_tongues::SPEECH_RECOGNIZE_CLIP_KIND
                | conduit_tongues::SPEECH_RECOGNIZE_WINDOWS_KIND
                | conduit_tongues::SPEECH_RECOGNIZE_COMMITTED_CLIPS_KIND
        )
    })
}

fn is_standing(placement: &PlannedGear) -> bool {
    matches!(
        placement.implementation_id.as_str(),
        conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION
            | conduit_std_offers::WHISPER_COMMITTED_CLIPS_IMPLEMENTATION
    )
}

impl PreparedWhisperLanguage {
    pub(super) fn prepare(placement: &conduit_core::PlannedGear) -> Result<Self, String> {
        let (request, coverage_digest) = if is_standing(placement) {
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
