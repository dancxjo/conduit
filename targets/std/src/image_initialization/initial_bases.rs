//! Affine initial owners composed before the one final IMAGE ledger.
use super::*;
use crate::kernel_preparation::{ImageMemoryLease, StagedImageMemory};
#[derive(Default)]
pub(crate) struct InitialBases<'a> {
    #[cfg(target_os = "linux")]
    pub(crate) body_residence: Option<std::sync::Arc<super::InitialBodyResidence>>,
    pub(crate) creche: Option<PreparedImageCreche>,
    pub(crate) cpu: Option<BaseProviderEntry>,
    pub(crate) quantity_face: Option<BaseProviderEntry>,
    pub(crate) compiler:
        Option<crate::selected_native_source::image_immediate::PreparedImageImmediate>,
    pub(crate) worker: Option<crate::selected_native_source::image_worker::PreparedImageWorker<'a>>,
    pub(crate) recognition: Option<super::InitialWhisper>,
    pub(crate) conversation_context: Option<crate::BodyConversationContextSource>,
    #[cfg(target_os = "linux")]
    pub(crate) microphone: Option<super::microphone::InitialMicrophone>,
    #[cfg(all(
        feature = "native-model-backing",
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    pub(crate) ryan: Option<super::ryan::InitialRyan>,
    #[cfg(all(target_os = "linux", feature = "native-model-backing"))]
    pub(crate) ollama: Option<super::ollama::InitialOllama>,
    pub(crate) memory: Option<StagedImageMemory<'a>>,
    pub(crate) playback: Option<(
        crate::hosted_audio::HostedPlaybackSelection,
        ImageMemoryLease,
    )>,
    #[cfg(all(target_os = "linux", feature = "linux-display"))]
    pub(crate) scanout: Option<Box<crate::selected_scanout::SelectedScanoutBase>>,
    #[cfg(all(target_os = "linux", feature = "linux-display"))]
    pub(crate) native_mask: Option<crate::selected_native_mask::InitialNativeMask>,
}
impl InitialBases<'_> {
    fn initial_entries(&self) -> impl Iterator<Item = &BaseProviderEntry> {
        [
            self.cpu.as_ref(),
            self.creche.as_ref().map(|selected| &selected.entry),
            self.worker.as_ref().map(|worker| &worker.definition().base),
            self.compiler
                .as_ref()
                .map(|compiler| &compiler.definition.base),
        ]
        .into_iter()
        .flatten()
        .chain(self.ryan_entry())
        .chain(self.microphone_entry())
        .chain(self.ollama_entry())
    }

    fn ollama_entry(&self) -> Option<&BaseProviderEntry> {
        #[cfg(all(target_os = "linux", feature = "native-model-backing"))]
        {
            self.ollama.as_ref().map(|ollama| &ollama.entry)
        }
        #[cfg(not(all(target_os = "linux", feature = "native-model-backing")))]
        {
            None
        }
    }

    fn microphone_entry(&self) -> Option<&BaseProviderEntry> {
        #[cfg(target_os = "linux")]
        {
            self.microphone.as_ref().map(|microphone| &microphone.entry)
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    pub(super) fn has_microphone(&self) -> bool {
        self.microphone_entry().is_some()
    }

    fn ryan_entry(&self) -> Option<&BaseProviderEntry> {
        #[cfg(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        {
            self.ryan.as_ref().map(|ryan| &ryan.entry)
        }
        #[cfg(not(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )))]
        {
            None
        }
    }

    pub(super) fn has_ryan(&self) -> bool {
        self.ryan_entry().is_some()
    }

    pub(super) fn has_body_residence(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.body_residence.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }
    pub(super) fn has_native(&self) -> bool {
        #[cfg(all(target_os = "linux", feature = "linux-display"))]
        {
            self.native_mask.is_some()
        }
        #[cfg(not(all(target_os = "linux", feature = "linux-display")))]
        {
            false
        }
    }
    pub(super) fn supports_native_implementation(&self, _id: &str) -> bool {
        #[cfg(target_os = "linux")]
        if self.body_residence.as_ref().is_some_and(|owner| {
            owner
                .capabilities
                .iter()
                .chain(owner.entries.iter().flat_map(|entry| &entry.capabilities))
                .any(|offer| offer.implementation.implementation_id.as_str() == _id)
        }) {
            return true;
        }
        if self.initial_entries().any(|entry| {
            entry
                .capabilities
                .iter()
                .any(|offer| offer.implementation.implementation_id.as_str() == _id)
        }) {
            return true;
        }

        if self.recognition.as_ref().is_some_and(|recognition| {
            recognition
                .entry
                .capabilities
                .iter()
                .any(|offer| offer.implementation.implementation_id.as_str() == _id)
        }) {
            return true;
        }
        #[cfg(all(target_os = "linux", feature = "linux-display"))]
        {
            self.native_mask.as_ref().is_some_and(|native| {
                native
                    .entry
                    .capabilities
                    .iter()
                    .any(|offer| offer.implementation.implementation_id.as_str() == _id)
            }) || (self.native_mask.is_some() && _id == "conduit.face/tee-kernel@1")
        }
        #[cfg(not(all(target_os = "linux", feature = "linux-display")))]
        {
            false
        }
    }
    pub(super) fn supports_native_base(&self, _id: &str, _kind: &str, _driver: &str) -> bool {
        #[cfg(target_os = "linux")]
        if self.body_residence.as_ref().is_some_and(|owner| {
            owner.entries.iter().any(|entry| {
                entry.base_id.as_str() == _id
                    && entry.mechanism_family.as_str() == _kind
                    && entry.implementation_id.as_str() == _driver
            })
        }) {
            return true;
        }
        if self.initial_entries().any(|entry| {
            entry.base_id.as_str() == _id
                && entry.mechanism_family.as_str() == _kind
                && entry.implementation_id.as_str() == _driver
        }) {
            return true;
        }

        if self.recognition.as_ref().is_some_and(|recognition| {
            recognition.entry.base_id.as_str() == _id
                && recognition.entry.mechanism_family.as_str() == _kind
                && recognition.entry.implementation_id.as_str() == _driver
        }) {
            return true;
        }
        #[cfg(all(target_os = "linux", feature = "linux-display"))]
        {
            self.scanout.as_ref().is_some_and(|scanout| {
                scanout.entry.base_id.as_str() == _id
                    && scanout.entry.mechanism_family.as_str() == _kind
                    && scanout.entry.implementation_id.as_str() == _driver
            }) || self.native_mask.as_ref().is_some_and(|native| {
                // The native constructor has already checked the selected
                // IMAGE against its Host configuration. Local presentation
                // preferences are consumed by the Mask and offer no resources.
                match (_kind, _driver) {
                    ("viewer/visual-preferences", "hosted/native-visual-preferences@1") => true,
                    ("locale/regional-preferences", "hosted/linux-regional-preferences@1") => {
                        native.supports_regional_preferences()
                    }
                    _ => false,
                }
            })
        }
        #[cfg(not(all(target_os = "linux", feature = "linux-display")))]
        {
            false
        }
    }
    pub(super) fn owns_native_pool(&self, _id: &str) -> bool {
        if self
            .compiler
            .as_ref()
            .is_some_and(|source| source.preparation_pool.as_str() == _id)
        {
            return true;
        }
        #[cfg(target_os = "linux")]
        if self.body_residence.as_ref().is_some_and(|owner| {
            owner
                .entries
                .iter()
                .flat_map(|entry| &entry.resources)
                .any(|pool| pool.pool_id.as_str() == _id)
        }) {
            return true;
        }
        if self.initial_entries().any(|entry| {
            entry
                .resources
                .iter()
                .any(|pool| pool.pool_id.as_str() == _id)
        }) {
            return true;
        }

        if self.recognition.as_ref().is_some_and(|recognition| {
            recognition
                .entry
                .resources
                .iter()
                .any(|pool| pool.pool_id.as_str() == _id)
        }) {
            return true;
        }
        #[cfg(all(target_os = "linux", feature = "linux-display"))]
        {
            self.native_mask.as_ref().is_some_and(|native| {
                native
                    .entry
                    .resources
                    .iter()
                    .any(|pool| pool.pool_id.as_str() == _id)
            })
        }
        #[cfg(not(all(target_os = "linux", feature = "linux-display")))]
        {
            false
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn project_native(
        &self,
        _config: &StdHostConfig,
        _registry: &mut BaseRegistry,
        _bases: &mut Vec<BaseProviderEntry>,
        _offers: &mut Vec<CapabilityOffer>,
        _classes: &mut BTreeSet<String>,
        _kinds: &mut BTreeSet<String>,
        _drivers: &mut BTreeSet<String>,
    ) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        if let Some(owner) = &self.body_residence {
            _offers.extend(owner.capabilities.iter().cloned());
            for entry in &owner.entries {
                _registry
                    .register(entry.clone())
                    .map_err(|error| format!("Body residence registry: {error:?}"))?;
                _bases.push(entry.clone());
                _classes.extend(
                    entry
                        .resources
                        .iter()
                        .map(|pool| pool.class_id.as_str().to_owned()),
                );
                _kinds.insert(entry.mechanism_family.as_str().to_owned());
                _drivers.insert(entry.implementation_id.as_str().to_owned());
            }
        }
        for entry in self.initial_entries() {
            _registry
                .register(entry.clone())
                .map_err(|error| format!("selected Base registry: {error:?}"))?;
            _bases.push(entry.clone());
            _classes.extend(
                entry
                    .resources
                    .iter()
                    .map(|pool| pool.class_id.as_str().to_owned()),
            );
            _kinds.insert(entry.mechanism_family.as_str().to_owned());
            _drivers.insert(entry.implementation_id.as_str().to_owned());
        }
        if let Some(recognition) = &self.recognition {
            _registry
                .register(recognition.entry.clone())
                .map_err(|error| format!("selected recognizer registry:{error:?}"))?;
            _bases.push(recognition.entry.clone());
            _classes.extend(
                recognition
                    .entry
                    .resources
                    .iter()
                    .map(|pool| pool.class_id.as_str().to_owned()),
            );
            _kinds.insert("speech/recognizer".into());
            _drivers.insert(conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION.into());
        }
        #[cfg(all(target_os = "linux", feature = "linux-display"))]
        if let Some(native) = &self.native_mask {
            let offered = native.offers(_config);
            _offers.extend(offered.capabilities.into_iter().filter(|offer| {
                !native
                    .entry
                    .capabilities
                    .iter()
                    .any(|owned| owned.capability_id == offer.capability_id)
            }));
            _registry
                .register(native.entry.clone())
                .map_err(|error| format!("selected native registry:{error:?}"))?;
            _bases.push(native.entry.clone());
            _classes.extend(
                native
                    .entry
                    .resources
                    .iter()
                    .map(|pool| pool.class_id.as_str().to_owned()),
            );
            _kinds.insert("display/scanout".into());
            _drivers.insert("display/linear-framebuffer@1".into());
        }
        Ok(())
    }
    pub(super) fn finish_native(&mut self, _host: &mut StdHost) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        if let Some(owner) = self.body_residence.take() {
            _host.body_residence = Some(owner);
        }
        #[cfg(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        if let Some(ryan) = self.ryan.take() {
            _host.ryan_body_voice = Some(ryan.provider);
        }
        #[cfg(target_os = "linux")]
        if let Some(microphone) = self.microphone.take() {
            _host.microphone = Some(microphone.adapter);
        }
        #[cfg(all(target_os = "linux", feature = "native-model-backing"))]
        if let Some(ollama) = self.ollama.take() {
            _host.local_model = Some(Box::new(ollama.adapter));
        }
        _host.selected_creche = self.creche.take();
        if let Some(compiler) = self.compiler.take() {
            compiler.finish(_host)?;
        }
        if let Some(worker) = self.worker.take() {
            worker.finish(_host)?;
        }
        if let Some(recognition) = self.recognition.take() {
            _host.speech_recognition = Some(recognition.adapter);
        }
        #[cfg(all(target_os = "linux", feature = "linux-display"))]
        if let Some(mut scanout) = self.scanout.take() {
            let initial = self
                .native_mask
                .take()
                .ok_or("selected scanout lacks fixed native owner")?;
            scanout.native_mask = Some(
                crate::selected_native_mask::SelectedNativeMaskBase::initialize(_host, initial)?,
            );
            _host.selected_scanout = Some(scanout);
        }
        Ok(())
    }
}
