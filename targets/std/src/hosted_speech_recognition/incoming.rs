//! One-use verification for a clip still being captured. No child or
//! transcript exists until the caller supplies the complete encoded clip.
use super::{
    discovery::verification::Verification, LaunchLanguage, WhisperFailure, WhisperSpeechAdapter,
};
use std::task::Poll;

pub struct IncomingClip<'a> {
    adapter: &'a mut WhisperSpeechAdapter,
    check: Option<Verification>,
}

impl WhisperSpeechAdapter {
    pub fn incoming_clip(&mut self) -> Result<IncomingClip<'_>, WhisperFailure> {
        self.begin_operation()?;
        let check = Verification::start(&self.discovery)?;
        Ok(IncomingClip {
            adapter: self,
            check: Some(check),
        })
    }
}

impl IncomingClip<'_> {
    /// Perform at most one bounded read. Ready means the remaining check
    /// must wait for the clip. Drop to cancel and close both descriptors.
    pub fn poll_verification(&mut self) -> Result<Poll<()>, WhisperFailure> {
        let mut check = self.check.take().ok_or(WhisperFailure::ProviderChanged)?;
        if !check.at_final_read() {
            if check.poll(&self.adapter.discovery)?.is_ready() {
                return Err(WhisperFailure::ProviderChanged);
            }
        }
        let status = if check.at_final_read() {
            Poll::Ready(())
        } else {
            Poll::Pending
        };
        self.check = Some(check);
        Ok(status)
    }

    pub fn recognize_clip(
        self,
        encoded: &[u8],
        language: &conduit_language::LanguageRequest,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Vec<u8>, WhisperFailure> {
        let check = self.check.ok_or(WhisperFailure::ProviderChanged)?;
        let progress = self.adapter.begin_checked_clip(
            encoded,
            LaunchLanguage::Request(language),
            &mut cancelled,
            Some(check),
        )?;
        self.adapter.wait_for_recognition(progress, cancelled)
    }
}
