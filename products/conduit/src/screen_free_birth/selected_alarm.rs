//! The selected reader plays the claimed occurrence as its own speech turn.
use std::{io::Write, path::Path};

use conduit_core::HostAdvertisement;
use conduit_face::Face;
use conduit_std_host::{
    spoken_face_mask::{ReaderCommand, SpokenFaceSession},
    terminal_mask_execution::HostedTerminalMaskExecution,
    RunControl,
};

use super::{debug_error, installed::present, selected_playback::SelectedPlayback};
use crate::durable_host::owner::AlarmEvent;

#[cfg(any(unix, windows))]
pub(super) fn claim(
    state_dir: &Path,
    face: &Face,
    advertisement: &HostAdvertisement,
) -> Result<Option<AlarmEvent>, String> {
    use crate::{durable_host::owner::AlarmClaim, durable_host_control};
    let (Some(body), Some(play)) = (&face.basis.body_id, &face.basis.active_play_id) else {
        return Ok(None);
    };
    match durable_host_control::alarm::claim(state_dir, body, &advertisement.boot_id, play)? {
        AlarmClaim::Claimed(event) => Ok(Some(event)),
        AlarmClaim::NotDue
        | AlarmClaim::Stale
        | AlarmClaim::Unavailable
        | AlarmClaim::AlreadyClaimed => Ok(None),
    }
}

#[cfg(not(any(unix, windows)))]
pub(super) fn claim(
    _state_dir: &Path,
    _face: &Face,
    _advertisement: &HostAdvertisement,
) -> Result<Option<AlarmEvent>, String> {
    Ok(None)
}

pub(super) fn speak(
    alarm: AlarmEvent,
    playback: &SelectedPlayback,
    advertisement: &HostAdvertisement,
    output: &mut impl Write,
) -> Result<(), String> {
    playback.verify_host(advertisement)?;
    let face = alarm.reading_face()?;
    let mut execution = HostedTerminalMaskExecution::new(advertisement).map_err(debug_error)?;
    let show = present(&face, &mut execution, output)?;
    let mut reading = SpokenFaceSession::new(face.clone(), show.clone()).map_err(debug_error)?;
    reading
        .command(&face, &show, ReaderCommand::ReadAll, 1)
        .map_err(debug_error)?;
    while let Some(batch) = reading.next_batch_with_limits(4, 64).map_err(debug_error)? {
        let result = playback
            .play(&face, &show, &batch, &RunControl::default())
            .map_err(debug_error)?;
        let spoken = playback.verify_receipt(&face, &show, &batch, &result)?;
        reading
            .acknowledge_batch(result.delivery())
            .map_err(debug_error)?;
        writeln!(output, "{}", playback.receipt_json(&result, &spoken))
            .map_err(|error| error.to_string())?;
    }
    execution.close_without_input().map_err(debug_error)
}

pub(super) fn wait_for_command(
    state_dir: &Path,
    input: &mut impl super::command_input::CommandInput,
    playback: Option<&SelectedPlayback>,
    face: &Face,
    advertisement: &HostAdvertisement,
    output: &mut impl Write,
) -> Result<super::command_input::InputEvent, String> {
    let Some(selected) = playback else {
        return Ok(input.next());
    };
    loop {
        if let Some(event) = input.next_with_timeout(std::time::Duration::from_millis(250)) {
            return Ok(event);
        }
        if let Some(alarm) = claim(state_dir, face, advertisement)? {
            speak(alarm, selected, advertisement, output)?;
            write!(output, "body> ").map_err(|error| error.to_string())?;
            output.flush().map_err(|error| error.to_string())?;
        }
    }
}
