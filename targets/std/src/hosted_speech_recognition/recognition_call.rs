//! One admitted recognition call retains its PCM identity until completion.
use super::discovery::verification::Verification;
use super::{process::WhisperProcess, workspace::CallFiles, WhisperFailure, WhisperSpeechAdapter};
use std::task::Poll;

// Keep one bounded scanner inline. Boxing it would allocate on every launch.
#[allow(clippy::large_enum_variant)]
enum Phase {
    Checking(Verification, Option<super::PreparedLanguage>),
    Running(WhisperProcess),
}

// The member reserves a single pending slot. Moving that state between polls
// must not allocate a new box on the Play path.
#[allow(clippy::large_enum_variant)]
pub(crate) enum RecognitionProgress {
    Pending(PendingRecognition),
    Completed(Vec<u8>),
}

pub(crate) struct PendingRecognition {
    phase: Phase,
    files: CallFiles,
    audio_sha256: [u8; 32],
    audio_extent_bytes: u32,
}

impl PendingRecognition {
    pub(super) fn new(
        check: Verification,
        argument: Option<super::PreparedLanguage>,
        files: CallFiles,
        audio_sha256: [u8; 32],
        audio_extent_bytes: u32,
    ) -> Self {
        Self {
            phase: Phase::Checking(check, argument),
            files,
            audio_sha256,
            audio_extent_bytes,
        }
    }

    pub(super) fn waiting_on_child(&self) -> bool {
        matches!(self.phase, Phase::Running(_))
    }

    pub(crate) fn poll(
        mut self,
        adapter: &mut WhisperSpeechAdapter,
        cancelled: bool,
    ) -> Result<RecognitionProgress, WhisperFailure> {
        if !self.files.belongs_to(&adapter.workspace) {
            return Err(WhisperFailure::ProviderChanged);
        }
        if cancelled {
            return Err(WhisperFailure::Cancelled);
        }
        let process = match &mut self.phase {
            Phase::Checking(check, argument) => {
                if check.poll(&adapter.discovery)?.is_pending() {
                    return Ok(RecognitionProgress::Pending(self));
                }
                let Some(language) = argument else {
                    return adapter
                        .finish_recognition("", self.audio_sha256, self.audio_extent_bytes, 0)
                        .map(RecognitionProgress::Completed);
                };
                let child = adapter.spawn(
                    &self.files.input(),
                    &self.files.output_base(),
                    language.as_str(),
                )?;
                self.phase = Phase::Running(WhisperProcess::prepare(child)?);
                return Ok(RecognitionProgress::Pending(self));
            }
            Phase::Running(process) => process,
        };
        let diagnostic_bytes = match process.poll(adapter.limits.timeout, cancelled)? {
            Poll::Pending => return Ok(RecognitionProgress::Pending(self)),
            Poll::Ready(bytes) => bytes,
        };
        let transcript = super::workspace::read_transcript(
            &self.files.output_base().with_extension("txt"),
            adapter.limits.maximum_text_bytes,
        )?;
        let transcript = match transcript.trim() {
            "[BLANK_AUDIO]" => "",
            text => text,
        };
        let result = adapter.finish_recognition(
            transcript,
            self.audio_sha256,
            self.audio_extent_bytes,
            diagnostic_bytes,
        )?;
        Ok(RecognitionProgress::Completed(result))
    }
}
