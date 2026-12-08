//! Bounded metadata discovery and explicit capture-mode command construction.
use super::*;

pub(super) fn capture_command(executable: &Path) -> Command {
    let mut command = Command::new(executable);
    // Canonical arecord may be aplay; mode must not depend on argv[0].
    command.arg("--capture");
    // ALSA can negotiate a different rate with a warning despite exit success.
    // Keep diagnostics stable so capture cannot mislabel that PCM timebase.
    command.env("LC_ALL", "C");
    command
}

pub(super) fn bounded_discovery(executable: &Path) -> Result<Vec<u8>, MicrophoneFailure> {
    let mut child = capture_command(executable)
        .arg("-l")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| MicrophoneFailure::DiscoveryFailed)?;
    let (status, listing, diagnostics) = provider_io::collect(
        &mut child,
        MAXIMUM_DISCOVERY_BYTES,
        MAXIMUM_DIAGNOSTIC_BYTES,
        Instant::now(),
        DISCOVERY_TIMEOUT,
        || false,
    )
    .map_err(|_| MicrophoneFailure::DiscoveryFailed)?;
    if !status.success() || listing.overflowed || diagnostics.overflowed {
        return Err(MicrophoneFailure::DiscoveryFailed);
    }
    Ok(listing.bytes)
}

impl AlsaMicrophoneDiscovery {
    /// Enumerates ALSA control metadata without opening a PCM capture stream.
    pub fn inspect(executable: impl AsRef<Path>) -> Result<Self, MicrophoneFailure> {
        let executable = exact_file(executable.as_ref())?;
        let digest = digest_file(&executable)?;
        Self::inspect_with_identity(executable, digest, Path::new("/sys/class/sound"))
    }

    /// Compare the checked provider before running its metadata-only listing.
    pub fn inspect_reviewed(
        executable: impl AsRef<Path>,
        expected_sha256: &str,
    ) -> Result<Self, MicrophoneFailure> {
        Self::inspect_reviewed_at(
            executable.as_ref(),
            expected_sha256,
            Path::new("/sys/class/sound"),
        )
    }

    pub(super) fn inspect_reviewed_at(
        executable: &Path,
        expected_sha256: &str,
        sound_root: &Path,
    ) -> Result<Self, MicrophoneFailure> {
        if !executable.is_absolute() {
            return Err(MicrophoneFailure::InvalidProvider);
        }
        let executable = exact_file(executable)?;
        let digest = digest_file(&executable)?;
        if digest != expected_sha256 {
            return Err(MicrophoneFailure::SelectionDrift);
        }
        Self::inspect_with_identity(executable, digest, sound_root)
    }

    fn inspect_with_identity(
        executable: PathBuf,
        executable_sha256: String,
        sound_root: &Path,
    ) -> Result<Self, MicrophoneFailure> {
        let output = bounded_discovery(&executable)?;
        if digest_file(&executable)? != executable_sha256 {
            return Err(MicrophoneFailure::SelectionDrift);
        }
        let listing =
            std::str::from_utf8(&output).map_err(|_| MicrophoneFailure::InvalidDiscovery)?;
        let observations = parse_arecord_list(listing, sound_root)?;
        Ok(Self {
            executable_sha256,
            executable,
            observations,
        })
    }

    pub fn initialize(
        self,
        selected: &AlsaMicrophoneObservation,
        limits: MicrophoneLimits,
    ) -> Result<AlsaMicrophoneAdapter, MicrophoneFailure> {
        self.initialize_with_format(selected, limits, AlsaMicrophoneFormat::ExactHardware)
    }

    pub fn initialize_with_format(
        self,
        selected: &AlsaMicrophoneObservation,
        limits: MicrophoneLimits,
        format: AlsaMicrophoneFormat,
    ) -> Result<AlsaMicrophoneAdapter, MicrophoneFailure> {
        validate_limits(limits)?;
        if self.observations.is_empty() {
            return Err(MicrophoneFailure::NoEndpoint);
        }
        let selection = self
            .observations
            .iter()
            .find(|candidate| *candidate == selected)
            .cloned()
            .ok_or(MicrophoneFailure::SelectionDrift)?;
        Ok(AlsaMicrophoneAdapter {
            format,
            discovery: self,
            selection,
            limits,
            last_receipt: None,
            image_backing: None,
        })
    }
}
