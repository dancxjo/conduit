//! One owned provider invocation, polled without waiting for child exit.
use super::{workspace, WhisperDiscovery, WhisperFailure, WhisperLimits, WhisperSpeechAdapter};
use conduit_audio::{PcmChannelLayout, PcmSampleRepresentation};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[path = "operation/diagnostics.rs"]
mod diagnostics;
use diagnostics::Diagnostics;

pub(crate) struct PendingRecognition {
    silent_input: Option<([u8; 32], u32)>,
    running: Option<RunningRecognition>,
}

struct RunningRecognition {
    child: Child,
    diagnostics: Option<Diagnostics>,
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
        self.diagnostics.take();
    }
}

pub(super) struct LaunchConfiguration<'a> {
    pub(super) discovery: &'a WhisperDiscovery,
    pub(super) workspace: &'a Path,
    pub(super) limits: WhisperLimits,
    #[cfg(target_os = "linux")]
    pub(super) process_address_space_bytes: Option<core::num::NonZeroU64>,
}

impl WhisperSpeechAdapter {
    pub(super) fn launch_configuration(&self) -> LaunchConfiguration<'_> {
        LaunchConfiguration {
            discovery: &self.discovery,
            workspace: &self.workspace,
            limits: self.limits,
            #[cfg(target_os = "linux")]
            process_address_space_bytes: self.process_address_space_bytes,
        }
    }
}

/// One provider argument resolved from the initialized Language declaration.
pub(super) struct PreparedWindowLanguage {
    bytes: [u8; 64],
    length: usize,
}

impl PreparedWindowLanguage {
    pub(super) fn prepare(
        adapter: &WhisperSpeechAdapter,
        request: &conduit_language::LanguageRequest,
    ) -> Result<Self, WhisperFailure> {
        let selected =
            crate::hosted_language::provider_language(adapter.discovery.coverage.as_ref(), request)
                .map_err(WhisperFailure::Language)?;
        let mut bytes = [0; 64];
        let destination = bytes
            .get_mut(..selected.len())
            .ok_or(WhisperFailure::Language(
                crate::hosted_language::HostedLanguageRefusal::Mapping,
            ))?;
        destination.copy_from_slice(selected.as_bytes());
        Ok(Self {
            bytes,
            length: selected.len(),
        })
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.length]).expect("prepared provider Language")
    }
}

#[derive(Clone, Copy)]
enum LaunchLanguage<'a> {
    Request(&'a conduit_language::LanguageRequest),
    Prepared(&'a PreparedWindowLanguage),
}

impl<'a> LaunchLanguage<'a> {
    fn resolve(self, discovery: &'a WhisperDiscovery) -> Result<&'a str, WhisperFailure> {
        match self {
            Self::Request(request) => {
                crate::hosted_language::provider_language(discovery.coverage.as_ref(), request)
                    .map_err(WhisperFailure::Language)
            }
            Self::Prepared(language) => Ok(language.as_str()),
        }
    }
}

impl LaunchConfiguration<'_> {
    fn begin_payload<'a>(
        &self,
        payload: impl IntoIterator<Item = &'a [u8]>,
        payload_len: u32,
        audio_sha256: [u8; 32],
        audio_extent_bytes: u32,
        language: LaunchLanguage<'_>,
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
        running.diagnostics = Some(Diagnostics::prepare(stderr)?);
        Ok(PendingRecognition {
            silent_input: None,
            running: Some(running),
        })
    }

    pub(super) fn begin_clip(
        &self,
        encoded: &[u8],
        language: &conduit_language::LanguageRequest,
        cancelled: impl FnMut() -> bool,
    ) -> Result<PendingRecognition, WhisperFailure> {
        self.begin_clip_with_language(encoded, LaunchLanguage::Request(language), cancelled)
    }

    pub(super) fn begin_prepared_clip(
        &self,
        encoded: &[u8],
        language: &PreparedWindowLanguage,
        cancelled: impl FnMut() -> bool,
    ) -> Result<PendingRecognition, WhisperFailure> {
        self.begin_clip_with_language(encoded, LaunchLanguage::Prepared(language), cancelled)
    }

    fn begin_clip_with_language(
        &self,
        encoded: &[u8],
        language: LaunchLanguage<'_>,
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
            language.resolve(self.discovery)?;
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
        language: LaunchLanguage<'_>,
    ) -> Result<Child, WhisperFailure> {
        let private_language = language.resolve(self.discovery)?;
        let mut command = Command::new(&self.discovery.executable);
        command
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
            .stderr(Stdio::piped());
        #[cfg(target_os = "linux")]
        limit_provider_resources(
            &mut command,
            self.limits.maximum_text_bytes,
            self.process_address_space_bytes,
        );
        command.spawn().map_err(|_| WhisperFailure::SpawnFailed)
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
            LaunchLanguage::Request(language),
            cancelled,
        )
    }

    pub(crate) fn poll_recognition(
        &mut self,
        operation: &mut PendingRecognition,
        cancelled: bool,
    ) -> Result<Option<Vec<u8>>, WhisperFailure> {
        let Some(result) = self
            .poll_recognition_with(operation, cancelled, |transcript| transcript.into_result())?
        else {
            return Ok(None);
        };
        match conduit_tongues::encode_speech_recognition_result(&result) {
            Ok(encoded) => Ok(Some(encoded)),
            Err(_) => {
                self.last_receipt.take();
                Err(WhisperFailure::OutputOverflow)
            }
        }
    }

    pub(crate) fn poll_recognition_with<T>(
        &mut self,
        operation: &mut PendingRecognition,
        cancelled: bool,
        complete: impl FnOnce(super::WhisperTranscript<'_>) -> Result<T, WhisperFailure>,
    ) -> Result<Option<T>, WhisperFailure> {
        if cancelled {
            operation.silent_input.take();
            operation.running.take();
            return Err(WhisperFailure::Cancelled);
        }
        if let Some((digest, extent)) = operation.silent_input.take() {
            return self
                .complete_transcript("", digest, extent, 0, complete)
                .map(Some);
        }
        let running = operation
            .running
            .as_mut()
            .ok_or(WhisperFailure::ProviderLost)?;
        if running.started.elapsed() >= self.limits.timeout {
            operation.running.take();
            return Err(WhisperFailure::Timeout);
        }
        let diagnostics = running
            .diagnostics
            .as_mut()
            .ok_or(WhisperFailure::ReadFailed)?;
        let diagnostic_bytes = match diagnostics.poll() {
            Ok(bytes) => bytes,
            Err(error) => {
                operation.running.take();
                return Err(error);
            }
        };
        let status = match running.child.try_wait() {
            Ok(Some(status)) => status,
            Ok(None) => return Ok(None),
            Err(error) => {
                eprintln!(
                    "conduit whisper provider wait failed pid={} errno={:?}",
                    running.child.id(),
                    error.raw_os_error(),
                );
                operation.running.take();
                return Err(WhisperFailure::ProviderLost);
            }
        };
        let Some(diagnostic_bytes) = diagnostic_bytes else {
            return Ok(None);
        };
        let running = operation
            .running
            .take()
            .expect("polled recognition is owned");
        if !status.success() {
            #[cfg(target_os = "linux")]
            {
                use std::os::unix::process::ExitStatusExt;
                if status.signal() == Some(libc::SIGXFSZ)
                    || running
                        .files
                        .output_base()
                        .with_extension("txt")
                        .metadata()
                        .is_ok_and(|metadata| {
                            metadata.len()
                                >= workspace::transcript_extent_with_sentinel(
                                    self.limits.maximum_text_bytes,
                                ) as u64
                        })
                {
                    return Err(WhisperFailure::OutputOverflow);
                }
            }
            #[cfg(unix)]
            let signal = std::os::unix::process::ExitStatusExt::signal(&status);
            #[cfg(not(unix))]
            let signal: Option<i32> = None;
            eprintln!(
                "conduit whisper provider exited pid={} code={:?} signal={signal:?} diagnostic_bytes={diagnostic_bytes}",
                running.child.id(),
                status.code(),
            );
            return Err(WhisperFailure::ProviderLost);
        }
        let mut transcript_bytes = [0; workspace::TRANSCRIPT_READ_BYTES];
        let transcript = workspace::read_transcript(
            &running.files.output_base().with_extension("txt"),
            self.limits.maximum_text_bytes,
            &mut transcript_bytes,
        )?;
        self.complete_transcript(
            transcript.trim(),
            running.audio_sha256,
            running.audio_extent_bytes,
            diagnostic_bytes as u16,
            complete,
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

#[cfg(target_os = "linux")]
fn limit_provider_resources(
    command: &mut Command,
    text_limit: u16,
    address_space_bytes: Option<core::num::NonZeroU64>,
) {
    use std::os::unix::process::CommandExt;

    // The WAV already exists and the provider only reads it. Give the child
    // one sentinel byte beyond the allowed transcript so a partial write
    // cannot appear to be a valid transcript at the exact limit.
    let extent = workspace::transcript_extent_with_sentinel(text_limit) as libc::rlim_t;
    let address_space = address_space_bytes.map(|bytes| bytes.get() as libc::rlim_t);
    // SAFETY: this hook only makes Linux resource-limit syscalls using
    // copied scalar data and reports errno. It takes no locks or allocations.
    unsafe {
        command.pre_exec(move || {
            lower_provider_limit(libc::RLIMIT_FSIZE, extent)?;
            if let Some(bytes) = address_space {
                lower_provider_limit(libc::RLIMIT_AS, bytes)?;
            }
            Ok(())
        });
    }
}

#[cfg(target_os = "linux")]
fn lower_provider_limit(
    #[cfg(target_env = "gnu")] resource: libc::__rlimit_resource_t,
    #[cfg(not(target_env = "gnu"))] resource: libc::c_int,
    extent: libc::rlim_t,
) -> std::io::Result<()> {
    let mut inherited = std::mem::MaybeUninit::<libc::rlimit>::uninit();
    // SAFETY: getrlimit writes one rlimit on success to the valid pointer.
    if unsafe { libc::getrlimit(resource, inherited.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let inherited = unsafe { inherited.assume_init() };
    if inherited.rlim_cur < extent || inherited.rlim_max < extent {
        return Err(std::io::Error::from_raw_os_error(libc::EPERM));
    }
    let limit = libc::rlimit {
        rlim_cur: extent,
        rlim_max: extent,
    };
    // SAFETY: limit is fully initialized and remains alive for the syscall.
    if unsafe { libc::setrlimit(resource, &limit) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
