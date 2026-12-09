//! Prepared boot-scoped speaker re-observation before an admitted PCM effect.
use super::{selected_identity::SelectedIdentity, HostedPlaybackSelection, PlaybackFailure};
use crate::hosted_process::{PreparedProcess, ProcessRequest, ProcessTerminal};
use std::{ffi::OsString, path::Path, time::Duration};

pub(super) struct PreparedSpeakerCheck {
    metadata: PreparedProcess,
    identity: SelectedIdentity,
}

pub(super) enum SpeakerCheckFailure {
    Cancelled,
    ExecutableChanged,
    Stale,
}

impl PreparedSpeakerCheck {
    pub(super) fn prepare(selection: &HostedPlaybackSelection) -> Result<Self, String> {
        let metadata = PreparedProcess::prepare_funded(
            &ProcessRequest {
                program: Path::new("/usr/bin/aplay"),
                arguments: &["--playback".into(), "-l".into()],
                environment: &[("LC_ALL".into(), "C".into())],
                stdin: &[],
                maximum_stdout_bytes: 64 * 1024,
                maximum_stderr_bytes: 4096,
                timeout: Duration::from_secs(5),
                require_process_group: true,
            },
            0,
        )
        .map_err(|_| "selected speaker metadata process preparation refused")?;
        Ok(Self {
            metadata,
            identity: SelectedIdentity::prepare(selection.observation.card_index)?,
        })
    }

    pub(super) fn retained_backing_bytes(&self) -> usize {
        self.identity.retained_backing_bytes() + self.metadata.reserved_backing_bytes()
    }

    pub(super) fn verify(
        &mut self,
        selection: &HostedPlaybackSelection,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), SpeakerCheckFailure> {
        selection
            .verify_executable_identity()
            .map_err(|_| SpeakerCheckFailure::ExecutableChanged)?;
        let (terminal, bounded) = self
            .metadata
            .capture(&[], cancelled)
            .map_err(|_| SpeakerCheckFailure::Stale)?;
        if matches!(terminal, ProcessTerminal::Cancelled) {
            return Err(SpeakerCheckFailure::Cancelled);
        }
        if bounded
            || !matches!(terminal, ProcessTerminal::Exited(status) if status.success())
            || self.metadata.stdout().observed_bytes > 64 * 1024
            || self.metadata.stderr().observed_bytes > 4096
        {
            return Err(SpeakerCheckFailure::Stale);
        }
        let listing = std::str::from_utf8(&self.metadata.stdout().retained)
            .map_err(|_| SpeakerCheckFailure::Stale)?;
        if !Self::matches_listing(&mut self.identity, selection, listing)? {
            return Err(SpeakerCheckFailure::Stale);
        }
        selection
            .verify_executable_identity()
            .map_err(|_: PlaybackFailure| SpeakerCheckFailure::ExecutableChanged)
    }

    fn matches_listing(
        identity: &mut SelectedIdentity,
        selection: &HostedPlaybackSelection,
        listing: &str,
    ) -> Result<bool, SpeakerCheckFailure> {
        let expected = &selection.observation;
        let mut matches = 0;
        for row in super::discovery_rows::playback_rows(listing) {
            let row = row.map_err(|_| SpeakerCheckFailure::Stale)?;
            if row.card_index == expected.card_index
                && row.card_id == expected.card_id
                && row.card_name == expected.card_name
                && row.device == expected.device
                && row.device_name == expected.device_name
                && identity.matches(&expected.base_identity)
            {
                matches += 1;
            }
        }
        Ok(matches == 1)
    }
}

pub(super) struct PreparedAplayStart {
    pub(super) speaker: PreparedSpeakerCheck,
    pub(super) command: PreparedProcess,
}

impl PreparedAplayStart {
    pub(super) fn prepare(
        selection: &HostedPlaybackSelection,
        reply: bool,
    ) -> Result<Self, String> {
        let speaker = PreparedSpeakerCheck::prepare(selection)?;
        let mut arguments = Vec::with_capacity(super::startup_chime::ARGUMENTS.len() + 1);
        arguments.extend(super::startup_chime::playback_arguments(reply).map(OsString::from));
        arguments.push(selection.alsa_target().into());
        let command = PreparedProcess::prepare_funded(
            &ProcessRequest {
                program: Path::new("/usr/bin/aplay"),
                arguments: &arguments,
                environment: &[("LC_ALL".into(), "C".into())],
                stdin: &[0],
                maximum_stdout_bytes: 0,
                maximum_stderr_bytes: 4096,
                timeout: Duration::from_millis(2500),
                require_process_group: true,
            },
            usize::from(super::PERIOD_FRAMES) * 4,
        )
        .map_err(|_| "selected speaker streaming process preparation refused")?;
        Ok(Self { speaker, command })
    }
}

#[cfg(all(test, target_os = "linux", conduit_prepared_process_layout))]
mod tests {
    use super::*;
    use crate::hosted_audio::AlsaPlaybackObservation;

    #[test]
    fn exact_prepared_speaker_matches_without_allocating() {
        const ROW: &str = "card 65535: Test [Test Card], device 2: PCM [Test PCM]";
        let selection = HostedPlaybackSelection::from_observation(
            AlsaPlaybackObservation {
                card_index: 65535,
                card_id: "Test".into(),
                card_name: "Test Card".into(),
                device: 2,
                device_name: "Test PCM".into(),
                base_identity: "alsa-card-65535".into(),
            },
            "boot/speaker-test".into(),
            conduit_core::OfferGeneration(1),
        );
        let mut check = PreparedSpeakerCheck::prepare(&selection).unwrap();
        let duplicate = format!("{ROW}\n{ROW}");
        let moved = ROW.replace("device 2", "device 3");
        let probe = crate::allocation_probe::begin();
        assert!(
            PreparedSpeakerCheck::matches_listing(&mut check.identity, &selection, ROW).ok()
                == Some(true)
        );
        assert!(
            PreparedSpeakerCheck::matches_listing(&mut check.identity, &selection, &duplicate).ok()
                == Some(false)
        );
        assert!(
            PreparedSpeakerCheck::matches_listing(&mut check.identity, &selection, &moved).ok()
                == Some(false)
        );
        assert_eq!(probe.finish(), 0);
    }
}
