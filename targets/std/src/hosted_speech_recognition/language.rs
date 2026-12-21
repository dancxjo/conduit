//! A provider argument derived from one exact checked Language declaration.
use super::{HostedLanguageRefusal, WhisperDiscovery, WhisperFailure};

#[derive(Clone, Copy)]
pub(crate) struct PreparedLanguage {
    declaration: [u8; 32],
    argument: [u8; 64],
    len: u8,
}

impl PreparedLanguage {
    pub(crate) fn new(
        declaration: [u8; 32],
        argument: &str,
    ) -> Result<Self, HostedLanguageRefusal> {
        if argument.is_empty()
            || argument.len() > 64
            || !argument.as_bytes()[0].is_ascii_alphabetic()
            || !argument
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err(HostedLanguageRefusal::Mapping);
        }
        let mut bytes = [0; 64];
        bytes[..argument.len()].copy_from_slice(argument.as_bytes());
        Ok(Self {
            declaration,
            argument: bytes,
            len: argument.len() as u8,
        })
    }

    pub(crate) fn from_selected_placement(
        discovery: &WhisperDiscovery,
        placement: &conduit_core::PlannedGear,
    ) -> Result<Self, HostedLanguageRefusal> {
        let [coverage] = placement.realization_properties.as_slice() else {
            return Err(HostedLanguageRefusal::Configuration);
        };
        use sha2::{Digest, Sha256};
        if discovery.coverage_profile.as_ref() != Some(coverage.profile()) {
            return Err(HostedLanguageRefusal::Configuration);
        }
        let selected_digest = Sha256::digest(coverage.canonical_value()).into();
        if discovery.coverage_digest != Some(selected_digest) {
            return Err(HostedLanguageRefusal::Artifact);
        }
        let (request_digest, request_profile) = discovery
            .language_request_type
            .as_ref()
            .ok_or(HostedLanguageRefusal::Configuration)?;
        let request = placement
            .configuration
            .iter()
            .find(|entry| entry.key == "language-request")
            .ok_or(HostedLanguageRefusal::Configuration)?;
        let conduit_core::ConfigurationValue::Structured(request) = &request.value else {
            return Err(HostedLanguageRefusal::Configuration);
        };
        if request.profile() != request_profile {
            return Err(HostedLanguageRefusal::Configuration);
        }
        let request = super::borrowed_request::BorrowedLanguageRequest::parse(
            request.canonical_value(),
            *request_digest,
        )?;
        let coverage = discovery
            .coverage
            .as_ref()
            .ok_or(HostedLanguageRefusal::Configuration)?;
        Self::new(selected_digest, request.provider_argument(coverage)?)
    }

    pub(super) fn as_str(&self) -> &str {
        core::str::from_utf8(&self.argument[..usize::from(self.len)])
            .expect("prepared ASCII provider Language argument")
    }
}

pub(crate) enum LaunchLanguage<'a> {
    Request(&'a conduit_language::LanguageRequest),
    Prepared(&'a PreparedLanguage),
}

impl<'a> LaunchLanguage<'a> {
    pub(super) fn resolve(
        self,
        discovery: &'a WhisperDiscovery,
    ) -> Result<&'a str, WhisperFailure> {
        match self {
            Self::Request(request) => {
                crate::hosted_language::provider_language(discovery.coverage.as_ref(), request)
                    .map_err(WhisperFailure::Language)
            }
            Self::Prepared(language) if discovery.coverage_digest == Some(language.declaration) => {
                Ok(language.as_str())
            }
            Self::Prepared(_) => Err(WhisperFailure::Language(HostedLanguageRefusal::Artifact)),
        }
    }
}
