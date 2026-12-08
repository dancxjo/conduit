//! Transactional attachment of an initialized recognizer before publication.
impl crate::StdHost {
    pub fn attach_whisper_clip_recognizer(
        &mut self,
        adapter: super::WhisperSpeechAdapter,
    ) -> Result<(), String> {
        self.kernel_resources.require_reference_reconfiguration()?;
        if !self.kernel_resources.is_idle() {
            return Err("recognizer cannot replace active Host reservations".into());
        }
        if self.speech_recognition.is_some() {
            return Err("std Host already has an initialized speech recognizer".into());
        }
        if adapter.limits().maximum_audio_bytes < conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32
            || adapter.limits().maximum_text_bytes
                < conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u16
        {
            return Err(
                "initialized Whisper adapter does not satisfy its offered clip profile".into(),
            );
        }
        let mut advertisement = self.advertisement.clone();
        let next = advertisement
            .offer_generation
            .0
            .checked_add(1)
            .ok_or("std Host offer generation exhausted")?;
        let base_id = conduit_core::HostBaseId::from("std/speech-recognition/whisper-clip");
        let mut registry = self.base_registry.clone();
        let capabilities = vec![
            adapter.clip_offer(),
            adapter.windows_offer(),
            #[cfg(any(test, feature = "playback-fixture"))]
            {
                let mut offer = conduit_std_offers::whisper_committed_clips_offer();
                offer.realization_properties = adapter.clip_offer().realization_properties;
                offer
            },
        ];
        registry
            .register(conduit_core::BaseProviderEntry {
                base_id: base_id.clone(),
                provider_instance_id: adapter.provider_identity().into(),
                provider_generation: next,
                implementation_id: conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION.into(),
                mechanism_family: "std.base/whisper-process@1".into(),
                enforcement_class: conduit_core::BaseEnforcementClass::Cooperative,
                lifecycle: conduit_core::BaseLifecycle::Ready,
                capabilities,
                resources: vec![conduit_core::resource_offer(
                    "std/whisper-process",
                    conduit_std_offers::WHISPER_PROCESS_RESOURCE_CLASS,
                    1,
                )],
            })
            .map_err(|e| format!("recognition Base registration: {e:?}"))?;
        registry
            .project_base_ready_into(&base_id, &mut advertisement)
            .map_err(|e| format!("recognition Base advertisement: {e:?}"))?;
        advertisement.capabilities.extend([
            conduit_std_offers::speech_endpoint_offer(),
            conduit_std_offers::recognized_turn_commit_offer(),
        ]);
        advertisement.offer_generation = conduit_core::OfferGeneration(next);
        advertisement.resources.sort();
        crate::normalize_capability_offers(&mut advertisement.capabilities)?;
        let resources = self.kernel_resources.replacement_for(&advertisement)?;
        self.advance_retained_spoken_offer_generation(advertisement.offer_generation)?;
        self.advertisement = advertisement;
        self.speech_recognition = Some(adapter);
        self.base_registry = registry;
        self.kernel_resources = resources;
        Ok(())
    }
}

#[cfg(all(test, unix))]
#[path = "host/tests.rs"]
mod tests;

#[cfg(feature = "playback-fixture")]
impl crate::StdHost {
    pub fn begin_fixture_committed_clip_call(
        &mut self,
        play: &mut crate::AdmittedRemoteFragment,
        request: conduit_kernel::scheduler::HostCallRequest,
    ) -> Result<bool, String> {
        if play.host_request_view(request)?.contract_id.as_str()
            != conduit_std_offers::WHISPER_COMMITTED_CLIPS_OPERATION
        {
            return Ok(false);
        }
        if !play.matches_current_host(self.advertisement()) {
            return Err("committed clip fixture differs from the selected Host".into());
        }
        play.begin_whisper_window(request, self.speech_recognition.as_mut(), || false)
    }

    pub fn poll_fixture_committed_clip_call(
        &mut self,
        play: &mut crate::AdmittedRemoteFragment,
    ) -> Result<bool, String> {
        if !play.matches_current_host(self.advertisement()) {
            return Err("committed clip fixture differs from the selected Host".into());
        }
        play.poll_whisper_window(self.speech_recognition.as_mut())
    }
}

/// A one-shot Play publishes only the receipts collected during its own run.
/// Preserve any preexisting adapter receipt for its original caller.
pub(crate) struct WhisperRunReceiptScope<'a> {
    adapter: &'a mut super::WhisperSpeechAdapter,
    prior: Option<super::RecognitionReceiptData>,
}

impl super::WhisperSpeechAdapter {
    pub(crate) fn scope_run_receipt(&mut self) -> WhisperRunReceiptScope<'_> {
        let prior = self.last_receipt.take();
        WhisperRunReceiptScope {
            adapter: self,
            prior,
        }
    }
}

impl WhisperRunReceiptScope<'_> {
    pub(crate) fn adapter(&mut self) -> &mut super::WhisperSpeechAdapter {
        self.adapter
    }
}

impl Drop for WhisperRunReceiptScope<'_> {
    fn drop(&mut self) {
        // Any unpublished receipt from this scope cannot be attributed by a
        // later run, including when this Play returned early with an error.
        self.adapter.last_receipt = self.prior.take();
    }
}
