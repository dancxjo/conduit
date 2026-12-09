//! Launch limits and confirmed child retirement for checked capture.
use super::{provider_discovery::capture_command, *};
use crate::kernel_preparation::ImageMemoryLease;

pub(super) const CAPTURE_ADDRESS_SPACE: usize = 128 * 1024 * 1024;
// Separate allowance for the finite Command, paths and launch handshake.
pub(super) const CAPTURE_LAUNCH_BACKING: usize = 64 * 1024;

#[cfg(target_os = "linux")]
fn limit_capture(command: &mut Command) -> Result<(), MicrophoneFailure> {
    use std::os::unix::process::CommandExt;
    command.env_clear().env("LC_ALL", "C");
    // The subprocess inherits both soft and hard ceilings before ALSA loads.
    unsafe {
        command.pre_exec(|| {
            let bytes = CAPTURE_ADDRESS_SPACE as libc::rlim_t;
            let address_space = libc::rlimit {
                rlim_cur: bytes,
                rlim_max: bytes,
            };
            let core = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            if libc::setrlimit(libc::RLIMIT_AS, &address_space) != 0
                || libc::setrlimit(libc::RLIMIT_CORE, &core) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn limit_capture(_: &mut Command) -> Result<(), MicrophoneFailure> {
    Err(MicrophoneFailure::InvalidProvider)
}

pub(super) fn stop_with_backing(child: &mut Child, backing: Option<ImageMemoryLease>) {
    let _ = child.kill();
    if child.wait().is_err() {
        // Unknown child custody must not release capacity for a replacement.
        std::mem::forget(backing);
    }
}

impl AlsaMicrophoneAdapter {
    pub(super) fn spawn(
        &self,
        duration: Option<u32>,
        funded: bool,
    ) -> Result<Child, MicrophoneFailure> {
        let device = format!(
            "{}:CARD={},DEV={}",
            self.format.device_prefix(),
            self.selection.card_id,
            self.selection.device
        );
        let mut command = capture_command(&self.discovery.executable);
        command.args([
            "--device",
            &device,
            "--format",
            "S16_LE",
            "--rate",
            "16000",
            "--channels",
            "1",
            "--fatal-errors",
            "--file-type",
            "raw",
        ]);
        if let Some(duration) = duration {
            command.args(["--samples", &capture_frames(duration).to_string()]);
        } else {
            // Standing capture keeps a finite device buffer for temporary
            // downstream pressure. Short periods make frames available promptly.
            command.args(["--buffer-time", "1500000", "--period-time", "20000"]);
        }
        if funded {
            limit_capture(&mut command)?;
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| MicrophoneFailure::SpawnFailed)
    }
}
