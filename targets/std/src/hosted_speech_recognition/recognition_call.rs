//! One admitted recognition call retains its PCM identity until completion.
use super::{process::WhisperProcess, workspace::CallFiles, WhisperFailure, WhisperSpeechAdapter};
use std::task::Poll;

pub(crate) enum RecognitionProgress {
    Pending(PendingRecognition),
    Completed(Vec<u8>),
}

pub(crate) struct PendingRecognition {
    process: WhisperProcess,
    files: CallFiles,
    audio_sha256: [u8; 32],
    audio_extent_bytes: u32,
}

impl PendingRecognition {
    pub(super) fn new(
        process: WhisperProcess,
        files: CallFiles,
        audio_sha256: [u8; 32],
        audio_extent_bytes: u32,
    ) -> Self {
        Self {
            process,
            files,
            audio_sha256,
            audio_extent_bytes,
        }
    }

    pub(crate) fn poll(
        mut self,
        adapter: &mut WhisperSpeechAdapter,
        cancelled: bool,
    ) -> Result<RecognitionProgress, WhisperFailure> {
        if !self.files.belongs_to(&adapter.workspace) {
            return Err(WhisperFailure::ProviderChanged);
        }
        let diagnostic_bytes = match self.process.poll(adapter.limits.timeout, cancelled)? {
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
