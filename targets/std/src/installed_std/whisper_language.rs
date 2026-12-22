//! Language requests retained per exact prepared recognition gear, before play.
use crate::hosted_speech_recognition::{LaunchLanguage, PreparedLanguage};
use conduit_core::PlanFragment;
use conduit_language::LanguageCoverage;
use conduit_plot::rust_binding::NativeRustBinding;
use sha2::{Digest, Sha256};

pub(super) struct WhisperLanguages(Vec<Option<PreparedLanguage>>);

impl WhisperLanguages {
    pub(super) fn retained_backing_bytes(fragment: &PlanFragment) -> Result<usize, String> {
        if fragment.placements.len() > super::MAX_NODES {
            return Err(
                "recognition Language preparation exceeds the admitted node profile".into(),
            );
        }
        let slots = if fragment.placements.iter().any(uses_whisper) {
            fragment.placements.len()
        } else {
            0
        };
        Ok(slots * core::mem::size_of::<Option<PreparedLanguage>>())
    }

    pub(super) fn prepare(
        fragment: &PlanFragment,
        identity: &conduit_plan_lowering::lowering::KernelIdentityMap,
    ) -> Result<Self, String> {
        Self::prepare_using(fragment, identity, prepare_owned)
    }

    pub(super) fn prepare_selected(
        fragment: &PlanFragment,
        identity: &conduit_plan_lowering::lowering::KernelIdentityMap,
        discovery: &crate::hosted_speech_recognition::WhisperDiscovery,
    ) -> Result<Self, String> {
        Self::prepare_using(fragment, identity, |placement| {
            PreparedLanguage::from_selected_placement(discovery, placement)
                .map_err(|error| format!("selected recognition Language preparation: {error:?}"))
        })
    }

    fn prepare_using(
        fragment: &PlanFragment,
        identity: &conduit_plan_lowering::lowering::KernelIdentityMap,
        prepare: impl Fn(&conduit_core::PlannedGear) -> Result<PreparedLanguage, String>,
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
            .filter(|placement| uses_whisper(placement))
            .peekable();
        if recognition.peek().is_none() {
            return Ok(Self(Vec::new()));
        }
        let mut prepared = vec![None; identity.placements.len()];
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
            *slot = Some(prepare(placement)?);
        }
        Ok(Self(prepared))
    }

    pub(super) fn get(&self, node: conduit_kernel::NodeId) -> Result<&PreparedLanguage, String> {
        self.0
            .get(usize::from(node.0))
            .and_then(Option::as_ref)
            .ok_or_else(|| "recognition request has no exact prepared Language".into())
    }
}

fn prepare_owned(placement: &conduit_core::PlannedGear) -> Result<PreparedLanguage, String> {
    let request = crate::hosted_language::request(placement)
        .map_err(|error| format!("recognition Language preparation: {error:?}"))?;
    let property = crate::hosted_language::exact_coverage_property(placement)
        .map_err(|error| format!("recognition declaration preparation: {error:?}"))?;
    let coverage = LanguageCoverage::decode(property.canonical_value())
        .map_err(|error| format!("recognition declaration preparation: {error:?}"))?;
    let argument = crate::hosted_language::provider_language(Some(&coverage), &request)
        .map_err(|error| format!("recognition Language preparation: {error:?}"))?;
    PreparedLanguage::new(Sha256::digest(property.canonical_value()).into(), argument)
        .map_err(|error| format!("recognition provider argument preparation: {error:?}"))
}

fn uses_whisper(placement: &conduit_core::PlannedGear) -> bool {
    // Other Backs for these Kinds need no Whisper launch argument or storage.
    matches!(
        (
            placement.kind_id.as_str(),
            placement.implementation_id.as_str()
        ),
        (
            conduit_tongues::SPEECH_RECOGNIZE_KIND,
            conduit_std_offers::WHISPER_SPEECH_IMPLEMENTATION
        ) | (
            conduit_tongues::SPEECH_RECOGNIZE_CLIP_KIND,
            conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION
        )
    )
}

impl PreparedLanguage {
    pub(super) fn begin_clip(
        &self,
        adapter: &mut crate::hosted_speech_recognition::WhisperSpeechAdapter,
        input: &[u8],
        cancelled: impl FnMut() -> bool,
    ) -> Result<
        crate::hosted_speech_recognition::RecognitionProgress,
        crate::hosted_speech_recognition::WhisperFailure,
    > {
        adapter.begin_clip_with_language(input, LaunchLanguage::Prepared(self), cancelled)
    }
}

pub(super) fn execute(
    adapter: Option<&mut crate::hosted_speech_recognition::WhisperSpeechAdapter>,
    language: &PreparedLanguage,
    contract: &str,
    input: &[u8],
    cancelled: impl FnMut() -> bool,
) -> Result<Vec<u8>, crate::hosted_speech_recognition::WhisperFailure> {
    let adapter =
        adapter.ok_or(crate::hosted_speech_recognition::WhisperFailure::MissingProvider)?;
    if contract == conduit_std_offers::WHISPER_CLIP_SPEECH_OPERATION {
        let mut cancelled = cancelled;
        let progress = language.begin_clip(adapter, input, &mut cancelled)?;
        adapter.wait_for_recognition(progress, cancelled)
    } else {
        adapter.recognize_with_language(input, LaunchLanguage::Prepared(language), cancelled)
    }
}
