//! Exact local whisper.cpp discovery and bounded speech recognition.

mod discovery;
mod host;
mod operation;
pub(crate) use operation::PendingRecognition;
mod window_worker;
mod workspace;
pub use crate::hosted_language::{
    language_request_literal, read_language_coverage, read_language_request, HostedLanguageRefusal,
};
pub use discovery::WhisperDiscovery;
pub(crate) use window_worker::WhisperWindowWorker;

use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static NEXT_WORKSPACE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WhisperLimits {
    pub maximum_audio_bytes: u32,
    pub maximum_text_bytes: u16,
    pub threads: u8,
    pub timeout: Duration,
}

impl WhisperLimits {
    /// Full existing clip profile, with explicit provider process limits.
    pub fn clip_recognition(threads: u8, timeout: Duration) -> Self {
        Self {
            maximum_audio_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
            maximum_text_bytes: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u16,
            threads,
            timeout,
        }
    }

    pub fn live_conversation(threads: u8, timeout: Duration) -> Self {
        let required = conduit_tongues::live_conversation_speech_requirements();
        Self {
            maximum_audio_bytes: required.recognition_audio_bytes(),
            maximum_text_bytes: required.recognized_text_bytes(),
            threads,
            timeout,
        }
    }

    fn validate(self) -> Result<Self, WhisperFailure> {
        if self.maximum_audio_bytes == 0
            || self.maximum_audio_bytes as usize > conduit_audio::MAXIMUM_PCM_CLIP_BYTES
            || self.maximum_text_bytes == 0
            || self.maximum_text_bytes as usize > conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES
            || !(1..=32).contains(&self.threads)
            || self.timeout.is_zero()
        {
            return Err(WhisperFailure::InvalidLimits);
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhisperFailure {
    MissingProvider,
    InvalidProvider,
    InvalidLimits,
    Language(HostedLanguageRefusal),
    InvalidPcm,
    InvalidClip,
    UnsupportedPcmProfile,
    AudioOverflow,
    SpawnFailed,
    ProviderLost,
    ProviderChanged,
    ReadFailed,
    OutputOverflow,
    Timeout,
    Cancelled,
}

impl core::fmt::Display for WhisperFailure {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "Whisper provider refusal: {self:?}")
    }
}

impl std::error::Error for WhisperFailure {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhisperRecognitionReceipt {
    pub audio_sha256: [u8; 32],
    pub text_sha256: Option<String>,
    pub text_bytes: u16,
    pub diagnostic_bytes: u16,
}

struct RecognitionReceiptData {
    audio_sha256: [u8; 32],
    text_sha256: Option<[u8; 32]>,
    text_bytes: u16,
    diagnostic_bytes: u16,
}

pub(crate) struct WhisperTranscript<'a> {
    pub(crate) text: &'a str,
    pub(crate) provider: &'a str,
    pub(crate) audio_sha256: [u8; 32],
    pub(crate) audio_extent_bytes: u32,
}

impl WhisperTranscript<'_> {
    pub(crate) fn into_result(
        self,
    ) -> Result<conduit_tongues::SpeechRecognitionResult, WhisperFailure> {
        if self.text.is_empty() {
            conduit_tongues::no_speech_result(
                self.audio_sha256,
                self.audio_extent_bytes,
                self.provider.into(),
            )
        } else {
            conduit_tongues::recognized_result(
                self.audio_sha256,
                self.audio_extent_bytes,
                self.provider.into(),
                self.text.into(),
            )
        }
        .map_err(|_| WhisperFailure::OutputOverflow)
    }
}

pub struct WhisperSpeechAdapter {
    discovery: Arc<WhisperDiscovery>,
    limits: WhisperLimits,
    workspace: PathBuf,
    #[cfg(target_os = "linux")]
    process_address_space_bytes: Option<core::num::NonZeroU64>,
    last_receipt: Option<RecognitionReceiptData>,
    provider_identity: String,
    coverage_digest: Option<[u8; 32]>,
    proof_pcm_clip: Option<Vec<u8>>,
    evidence_text: Option<WhisperEvidenceText>,
}

#[derive(Clone)]
pub struct WhisperEvidenceText(Arc<Mutex<Vec<u8>>>);

impl WhisperEvidenceText {
    pub fn bytes(&self) -> Result<Vec<u8>, WhisperFailure> {
        self.0
            .lock()
            .map(|bytes| bytes.clone())
            .map_err(|_| WhisperFailure::ReadFailed)
    }
}

impl WhisperDiscovery {
    /// Prepare a Linux provider whose child alone receives the given virtual
    /// address-space ceiling. The caller must fund this from its selected budget.
    #[cfg(target_os = "linux")]
    pub fn initialize_with_address_space_limit(
        self,
        limits: WhisperLimits,
        bytes: core::num::NonZeroU64,
    ) -> Result<WhisperSpeechAdapter, WhisperFailure> {
        let mut adapter = self.initialize(limits)?;
        adapter.bind_process_address_space_limit(bytes)?;
        Ok(adapter)
    }

    pub fn initialize(self, limits: WhisperLimits) -> Result<WhisperSpeechAdapter, WhisperFailure> {
        let limits = limits.validate()?;
        self.verify()?;
        let coverage_digest = self
            .coverage
            .as_ref()
            .map(|coverage| {
                let property = conduit_language::language_coverage_property(coverage.clone())
                    .map_err(|error| {
                        WhisperFailure::Language(HostedLanguageRefusal::Coverage(error))
                    })?;
                Ok(Sha256::digest(property.canonical_value()).into())
            })
            .transpose()?;
        let sequence = NEXT_WORKSPACE.fetch_add(1, Ordering::Relaxed);
        let workspace =
            std::env::temp_dir().join(format!("conduit-whisper-{}-{sequence}", std::process::id()));
        workspace::private_directory(&workspace)?;
        let provider_identity = self.provider_identity();
        Ok(WhisperSpeechAdapter {
            discovery: Arc::new(self),
            limits,
            workspace,
            #[cfg(target_os = "linux")]
            process_address_space_bytes: None,
            last_receipt: None,
            provider_identity,
            coverage_digest,
            proof_pcm_clip: None,
            evidence_text: None,
        })
    }
}

impl WhisperSpeechAdapter {
    #[cfg(target_os = "linux")]
    pub(crate) fn bind_process_address_space_limit(
        &mut self,
        bytes: core::num::NonZeroU64,
    ) -> Result<(), WhisperFailure> {
        let limit =
            libc::rlim_t::try_from(bytes.get()).map_err(|_| WhisperFailure::InvalidLimits)?;
        if bytes.get() <= self.discovery.model_bytes
            || limit == libc::RLIM_INFINITY
            || self
                .process_address_space_bytes
                .is_some_and(|existing| existing != bytes)
        {
            return Err(WhisperFailure::InvalidLimits);
        }
        self.process_address_space_bytes = Some(bytes);
        Ok(())
    }

    /// Retain the bounded transcript from this adapter for proof publication.
    /// The complete maximum is allocated before Play so capture cannot hide
    /// runtime growth.
    pub fn enable_evidence_text(&mut self) -> WhisperEvidenceText {
        let capture = WhisperEvidenceText(Arc::new(Mutex::new(Vec::with_capacity(
            self.limits.maximum_text_bytes as usize,
        ))));
        self.evidence_text = Some(capture.clone());
        capture
    }

    #[cfg(feature = "local-model-proof")]
    pub(crate) fn set_proof_pcm_clip(&mut self, clip: Vec<u8>) -> Result<(), WhisperFailure> {
        let decoded =
            conduit_audio::decode_pcm_clip(&clip).map_err(|_| WhisperFailure::InvalidClip)?;
        if *decoded.profile.sample_rate_hz() != 16_000
            || *decoded.profile.layout() != conduit_audio::PcmChannelLayout::Mono
            || *decoded.profile.representation()
                != conduit_audio::PcmSampleRepresentation::Signed16LittleEndian
        {
            return Err(WhisperFailure::UnsupportedPcmProfile);
        }
        self.proof_pcm_clip = Some(clip);
        Ok(())
    }

    pub(crate) fn proof_pcm_clip(&self) -> Option<&[u8]> {
        self.proof_pcm_clip.as_deref()
    }

    pub fn discovery(&self) -> &WhisperDiscovery {
        &self.discovery
    }

    pub(crate) fn validate_language_declaration(
        &self,
        expected: [u8; 32],
    ) -> Result<(), WhisperFailure> {
        if self.coverage_digest != Some(expected) {
            return Err(WhisperFailure::Language(HostedLanguageRefusal::Artifact));
        }
        Ok(())
    }

    pub(crate) fn validate_standing_language(
        &self,
        expected: [u8; 32],
        request: &conduit_language::LanguageRequest,
    ) -> Result<(), WhisperFailure> {
        self.validate_language_declaration(expected)?;
        crate::hosted_language::provider_language(self.discovery.coverage.as_ref(), request)
            .map(|_| ())
            .map_err(WhisperFailure::Language)
    }

    pub fn limits(&self) -> WhisperLimits {
        self.limits
    }

    pub fn provider_identity(&self) -> String {
        self.provider_identity.clone()
    }

    pub fn offer(&self) -> conduit_core::CapabilityOffer {
        let mut offer = conduit_std_offers::whisper_speech_offer();
        offer.realization_properties =
            crate::hosted_language::properties(self.discovery.coverage.as_ref());
        offer
    }

    pub fn clip_offer(&self) -> conduit_core::CapabilityOffer {
        let mut offer = conduit_std_offers::whisper_clip_speech_offer();
        offer.realization_properties =
            crate::hosted_language::properties(self.discovery.coverage.as_ref());
        offer
    }

    pub(crate) fn windows_offer(&self) -> conduit_core::CapabilityOffer {
        let mut offer = conduit_std_offers::whisper_windows_offer();
        offer.realization_properties =
            crate::hosted_language::properties(self.discovery.coverage.as_ref());
        offer
    }

    pub fn recognize(
        &mut self,
        encoded: &[u8],
        language: &conduit_language::LanguageRequest,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Vec<u8>, WhisperFailure> {
        self.begin_operation()?;
        if encoded.len() > self.limits.maximum_audio_bytes as usize {
            return Err(WhisperFailure::AudioOverflow);
        }
        let (header, payload) =
            PcmFrameHeader::decode_frame(encoded).map_err(|_| WhisperFailure::InvalidPcm)?;
        if header.representation != PcmSampleRepresentation::Signed16LittleEndian
            || header.layout != PcmChannelLayout::Mono
            || header.sample_rate_hz != 16_000
            || header.discontinuity
        {
            return Err(WhisperFailure::UnsupportedPcmProfile);
        }
        let audio_sha256: [u8; 32] = Sha256::digest(encoded).into();
        self.recognize_payload(
            std::iter::once(payload),
            payload.len() as u32,
            audio_sha256,
            encoded.len() as u32,
            language,
            cancelled,
        )
    }

    pub fn recognize_clip(
        &mut self,
        encoded: &[u8],
        language: &conduit_language::LanguageRequest,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Vec<u8>, WhisperFailure> {
        let mut operation = self.begin_clip(encoded, language, &mut cancelled)?;
        self.wait_for_recognition(&mut operation, cancelled)
    }

    pub(crate) fn begin_clip(
        &mut self,
        encoded: &[u8],
        language: &conduit_language::LanguageRequest,
        cancelled: impl FnMut() -> bool,
    ) -> Result<PendingRecognition, WhisperFailure> {
        self.begin_operation()?;
        self.launch_configuration()
            .begin_clip(encoded, language, cancelled)
    }

    pub(crate) fn begin_operation(&mut self) -> Result<(), WhisperFailure> {
        self.last_receipt = None;
        if let Some(capture) = &self.evidence_text {
            capture
                .0
                .lock()
                .map_err(|_| WhisperFailure::ReadFailed)?
                .clear();
        }
        Ok(())
    }

    fn recognize_payload<'a>(
        &mut self,
        payload: impl IntoIterator<Item = &'a [u8]>,
        payload_len: u32,
        audio_sha256: [u8; 32],
        audio_extent_bytes: u32,
        language: &conduit_language::LanguageRequest,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Vec<u8>, WhisperFailure> {
        let mut operation = self.begin_payload(
            payload,
            payload_len,
            audio_sha256,
            audio_extent_bytes,
            language,
            &mut cancelled,
        )?;
        self.wait_for_recognition(&mut operation, cancelled)
    }

    fn complete_transcript<T>(
        &mut self,
        transcript: &str,
        audio_sha256: [u8; 32],
        audio_extent_bytes: u32,
        diagnostic_bytes: u16,
        complete: impl FnOnce(WhisperTranscript<'_>) -> Result<T, WhisperFailure>,
    ) -> Result<T, WhisperFailure> {
        if transcript.len() > self.limits.maximum_text_bytes as usize {
            return Err(WhisperFailure::OutputOverflow);
        }
        if let Some(capture) = &self.evidence_text {
            let mut bytes = capture.0.lock().map_err(|_| WhisperFailure::ReadFailed)?;
            bytes.clear();
            bytes.extend_from_slice(transcript.as_bytes());
        }
        let value = complete(WhisperTranscript {
            text: transcript,
            provider: &self.provider_identity,
            audio_sha256,
            audio_extent_bytes,
        })?;
        self.last_receipt = Some(RecognitionReceiptData {
            audio_sha256,
            text_sha256: (!transcript.is_empty())
                .then(|| Sha256::digest(transcript.as_bytes()).into()),
            text_bytes: transcript.len() as u16,
            diagnostic_bytes,
        });
        Ok(value)
    }

    pub fn take_receipt(&mut self) -> Option<WhisperRecognitionReceipt> {
        let receipt = self.last_receipt.take()?;
        Some(WhisperRecognitionReceipt {
            audio_sha256: receipt.audio_sha256,
            text_sha256: receipt
                .text_sha256
                .map(|digest| format!("{:x}", sha2::digest::Output::<Sha256>::from(digest))),
            text_bytes: receipt.text_bytes,
            diagnostic_bytes: receipt.diagnostic_bytes,
        })
    }
}

impl Drop for WhisperSpeechAdapter {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.workspace);
    }
}

#[cfg(test)]
mod tests;

#[cfg(all(test, unix))]
mod reuse_tests;
