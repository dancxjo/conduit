//! One owned provider invocation, polled without waiting for child exit.
use super::{workspace, WhisperDiscovery, WhisperFailure, WhisperLimits, WhisperSpeechAdapter};
use conduit_audio::{PcmChannelLayout, PcmSampleRepresentation};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    process::{Child, Command, Stdio},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAXIMUM_DIAGNOSTIC_BYTES: usize = 8 * 1024;

pub(crate) struct PendingRecognition {
    silent_input: Option<([u8; 32], u32)>,
    running: Option<RunningRecognition>,
}

struct RunningRecognition {
    child: Child,
    diagnostics: Option<JoinHandle<Result<usize, WhisperFailure>>>,
    files: workspace::CallFiles,
    started: Instant,
    audio_sha256: [u8; 32],
    audio_extent_bytes: u32,
}

impl PendingRecognition {
    pub(super) fn silence(audio_sha256: [u8; 32], audio_extent_bytes: u32) -> Self {
        Self {
            silent_input: Some((audio_sha256, audio_extent_bytes)),
            running: None,
        }
    }
}

impl Drop for RunningRecognition {
    fn drop(&mut self) {
        // A dropped or cancelled operation owns the trusted child and its
        // private files until the process and diagnostic reader have retired.
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(diagnostics) = self.diagnostics.take() {
            let _ = diagnostics.join();
        }
    }
}

pub(super) struct LaunchConfiguration<'a> {
    pub(super) discovery: &'a WhisperDiscovery,
    pub(super) workspace: &'a Path,
    pub(super) limits: WhisperLimits,
}

impl WhisperSpeechAdapter {
    pub(super) fn launch_configuration(&self) -> LaunchConfiguration<'_> {
        LaunchConfiguration {
            discovery: &self.discovery,
            workspace: &self.workspace,
            limits: self.limits,
        }
    }
}

impl LaunchConfiguration<'_> {
    pub(super) fn begin_payload<'a>(
        &self,
        payload: impl IntoIterator<Item = &'a [u8]>,
        payload_len: u32,
        audio_sha256: [u8; 32],
        audio_extent_bytes: u32,
        language: &conduit_language::LanguageRequest,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<PendingRecognition, WhisperFailure> {
        if cancelled() {
            return Err(WhisperFailure::Cancelled);
        }
        self.discovery.verify_until(&mut cancelled)?;
        let files = workspace::CallFiles::create(&self.workspace)?;
        let wav = files.input();
        workspace::write_wav(&wav, payload_len, payload)?;
        if cancelled() {
            return Err(WhisperFailure::Cancelled);
        }
        let child = self.spawn(&wav, &files.output_base(), language)?;
        let mut running = RunningRecognition {
            child,
            diagnostics: None,
            files,
            started: Instant::now(),
            audio_sha256,
            audio_extent_bytes,
        };
        let stderr = running
            .child
            .stderr
            .take()
            .ok_or(WhisperFailure::ReadFailed)?;
        let diagnostics = thread::Builder::new()
            .spawn(move || read_diagnostic_extent(stderr))
            .map_err(|_| WhisperFailure::ReadFailed)?;
        running.diagnostics = Some(diagnostics);
        Ok(PendingRecognition {
            silent_input: None,
            running: Some(running),
        })
    }

    pub(super) fn begin_clip(
        &self,
        encoded: &[u8],
        language: &conduit_language::LanguageRequest,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<PendingRecognition, WhisperFailure> {
        if encoded.len() > self.limits.maximum_audio_bytes as usize {
            return Err(WhisperFailure::AudioOverflow);
        }
        let clip =
            conduit_audio::PcmClipView::decode(encoded).map_err(|_| WhisperFailure::InvalidClip)?;
        let profile = clip.profile();
        if *profile.representation() != PcmSampleRepresentation::Signed16LittleEndian
            || *profile.layout() != PcmChannelLayout::Mono
            || *profile.sample_rate_hz() != 16_000
        {
            return Err(WhisperFailure::UnsupportedPcmProfile);
        }
        let audio_sha256: [u8; 32] = Sha256::digest(encoded).into();
        // An all-zero PCM clip cannot contain speech. Keep this exact check
        // separate from provider decisions about quiet but nonzero audio.
        if clip
            .frames()
            .all(|frame| frame.payload.iter().all(|byte| *byte == 0))
        {
            if cancelled() {
                return Err(WhisperFailure::Cancelled);
            }
            self.discovery.verify_until(&mut cancelled)?;
            crate::hosted_language::provider_language(self.discovery.coverage.as_ref(), language)
                .map_err(WhisperFailure::Language)?;
            if cancelled() {
                return Err(WhisperFailure::Cancelled);
            }
            return Ok(PendingRecognition::silence(
                audio_sha256,
                encoded.len() as u32,
            ));
        }
        self.begin_payload(
            clip.frames().map(|frame| frame.payload),
            clip.frame_count() * 2,
            audio_sha256,
            encoded.len() as u32,
            language,
            cancelled,
        )
    }

    fn spawn(
        &self,
        wav: &Path,
        output_base: &Path,
        language: &conduit_language::LanguageRequest,
    ) -> Result<Child, WhisperFailure> {
        let private_language =
            crate::hosted_language::provider_language(self.discovery.coverage.as_ref(), language)
                .map_err(WhisperFailure::Language)?;
        Command::new(&self.discovery.executable)
            .args(["--language", private_language])
            .args(["--model"])
            .arg(&self.discovery.model)
            .args(["--file"])
            .arg(wav)
            .args(["--output-txt", "--output-file"])
            .arg(output_base)
            .args(["--no-timestamps", "--no-prints"])
            .args(["--threads"])
            .arg(self.limits.threads.to_string())
            .args(["--processors", "1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| WhisperFailure::SpawnFailed)
    }
}

impl WhisperSpeechAdapter {
    pub(super) fn begin_payload<'a>(
        &mut self,
        payload: impl IntoIterator<Item = &'a [u8]>,
        payload_len: u32,
        audio_sha256: [u8; 32],
        audio_extent_bytes: u32,
        language: &conduit_language::LanguageRequest,
        cancelled: impl FnMut() -> bool,
    ) -> Result<PendingRecognition, WhisperFailure> {
        self.launch_configuration().begin_payload(
            payload,
            payload_len,
            audio_sha256,
            audio_extent_bytes,
            language,
            cancelled,
        )
    }

    pub(crate) fn poll_recognition(
        &mut self,
        operation: &mut PendingRecognition,
        cancelled: bool,
    ) -> Result<Option<Vec<u8>>, WhisperFailure> {
        if cancelled {
            operation.silent_input.take();
            operation.running.take();
            return Err(WhisperFailure::Cancelled);
        }
        if let Some((digest, extent)) = operation.silent_input.take() {
            return self.record_result("", digest, extent, 0).map(Some);
        }
        let running = operation
            .running
            .as_mut()
            .ok_or(WhisperFailure::ProviderLost)?;
        if running.started.elapsed() >= self.limits.timeout {
            operation.running.take();
            return Err(WhisperFailure::Timeout);
        }
        let status = match running.child.try_wait() {
            Ok(Some(status)) => status,
            Ok(None) => return Ok(None),
            Err(_) => {
                operation.running.take();
                return Err(WhisperFailure::ProviderLost);
            }
        };
        if running
            .diagnostics
            .as_ref()
            .is_some_and(|reader| !reader.is_finished())
        {
            return Ok(None);
        }
        let mut running = operation
            .running
            .take()
            .expect("polled recognition is owned");
        let diagnostic_bytes = running
            .diagnostics
            .take()
            .ok_or(WhisperFailure::ReadFailed)?
            .join()
            .map_err(|_| WhisperFailure::ReadFailed)??;
        if !status.success() {
            return Err(WhisperFailure::ProviderLost);
        }
        let mut transcript_bytes = [0; workspace::TRANSCRIPT_READ_BYTES];
        let transcript = workspace::read_transcript(
            &running.files.output_base().with_extension("txt"),
            self.limits.maximum_text_bytes,
            &mut transcript_bytes,
        )?;
        self.record_result(
            transcript.trim(),
            running.audio_sha256,
            running.audio_extent_bytes,
            diagnostic_bytes as u16,
        )
        .map(Some)
    }

    pub(super) fn wait_for_recognition(
        &mut self,
        operation: &mut PendingRecognition,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Vec<u8>, WhisperFailure> {
        loop {
            if let Some(bytes) = self.poll_recognition(operation, cancelled())? {
                return Ok(bytes);
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}

fn read_diagnostic_extent(reader: impl Read) -> Result<usize, WhisperFailure> {
    let bytes = std::io::copy(
        &mut reader.take((MAXIMUM_DIAGNOSTIC_BYTES + 1) as u64),
        &mut std::io::sink(),
    )
    .map_err(|_| WhisperFailure::ReadFailed)? as usize;
    if bytes > MAXIMUM_DIAGNOSTIC_BYTES {
        return Err(WhisperFailure::OutputOverflow);
    }
    Ok(bytes)
}
