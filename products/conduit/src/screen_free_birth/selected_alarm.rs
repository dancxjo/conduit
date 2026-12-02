//! The selected reader plays the claimed occurrence as its own speech turn.
use std::{io::Write, path::Path};

use conduit_core::HostAdvertisement;
use conduit_face::Face;
use conduit_std_host::{
    spoken_face_mask::{ReaderCommand, SpokenFaceSession, SpokenTurnOutcome},
    terminal_face_mask::TerminalMaskExecution,
    terminal_mask_execution::HostedTerminalMaskExecution,
    RunControl,
};

use super::{debug_error, installed::present, selected_playback::SelectedPlayback};
use crate::durable_host::owner::AlarmEvent;
#[cfg(any(unix, windows))]
use crate::durable_host::owner::AlarmOutcome;

#[cfg(any(unix, windows))]
pub(super) fn claim(
    state_dir: &Path,
    face: &Face,
    advertisement: &HostAdvertisement,
) -> Result<Option<AlarmEvent>, String> {
    use crate::{durable_host::owner::AlarmClaim, durable_host_control};
    let Some(body) = &face.basis.body_id else {
        return Ok(None);
    };
    match durable_host_control::alarm::claim(state_dir, body, &advertisement.boot_id)? {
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
    state_dir: &Path,
    alarm: AlarmEvent,
    playback: &SelectedPlayback,
    advertisement: &HostAdvertisement,
    output: &mut impl Write,
) -> Result<(), String> {
    let played = verify_current(state_dir, &alarm, advertisement)
        .and_then(|()| play(&alarm, playback, advertisement, output));
    #[cfg(any(unix, windows))]
    {
        let outcome = match &played {
            Ok(speaker_play) => AlarmOutcome::Played {
                speaker_play: speaker_play.clone(),
            },
            Err(_) => AlarmOutcome::Failed,
        };
        let acknowledged = crate::durable_host_control::alarm::settle(
            state_dir,
            alarm.play(),
            &advertisement.boot_id,
            outcome,
        );
        played?;
        acknowledged
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = state_dir;
        played.map(|_| ())
    }
}

fn verify_current(
    state_dir: &Path,
    alarm: &AlarmEvent,
    advertisement: &HostAdvertisement,
) -> Result<(), String> {
    let mut truth = crate::durable_host_control::inspect_owned_body(state_dir)?;
    let current = serde_json::from_value::<conduit_body::BodyPlayIdentity>(
        truth["realization"]["play"].take(),
    )
    .map_err(|_| "alarm Body Play is no longer current")?;
    if &current != alarm.play()
        || truth["host"]["boot_id"].as_str() != Some(advertisement.boot_id.as_str())
        || truth["host"]["host_id"].as_str() != Some(advertisement.host_id.as_str())
    {
        return Err("alarm Body Play or Host Boot changed before speaker playback".into());
    }
    Ok(())
}

fn play(
    alarm: &AlarmEvent,
    playback: &SelectedPlayback,
    advertisement: &HostAdvertisement,
    output: &mut impl Write,
) -> Result<conduit_core::ActivePlayId, String> {
    playback.verify_host(advertisement)?;
    let face = alarm.reading_face()?;
    let mut execution = HostedTerminalMaskExecution::new(advertisement).map_err(debug_error)?;
    let show = present(&face, &mut execution, output)?;
    let mut reading = SpokenFaceSession::new(face.clone(), show.clone()).map_err(debug_error)?;
    reading
        .command(&face, &show, ReaderCommand::ReadAll, 1)
        .map_err(debug_error)?;
    let batch = reading
        .next_batch_with_limits(4, 64)
        .map_err(debug_error)?
        .ok_or("alarm reading produced no speech")?;
    let result = playback
        .play(&face, &show, &batch, &RunControl::default())
        .map_err(debug_error)?;
    let spoken = playback.verify_receipt(&face, &show, &batch, &result)?;
    let terminal = reading
        .acknowledge_batch(result.delivery())
        .map_err(debug_error)?;
    writeln!(output, "{}", playback.receipt_json(&result, &spoken))
        .map_err(|error| error.to_string())?;
    execution.close_without_input().map_err(debug_error)?;
    if !terminal.is_some_and(|receipt| matches!(receipt.outcome, SpokenTurnOutcome::Completed)) {
        return Err("alarm speech did not complete in its one selected Play".into());
    }
    Ok(conduit_core::ActivePlayId::from(result.playback_play_id))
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
    let mut reported_unknown = false;
    loop {
        if let Some(event) = input.next_with_timeout(std::time::Duration::from_millis(250)) {
            return Ok(event);
        }
        match claim(state_dir, face, advertisement) {
            Ok(event) => {
                reported_unknown = false;
                if let Some(alarm) = event {
                    speak(state_dir, alarm, selected, advertisement, output)?;
                    write!(output, "body> ").map_err(|error| error.to_string())?;
                    output.flush().map_err(|error| error.to_string())?;
                }
            }
            Err(error) if error == crate::durable_host_control::CONTROL_OUTCOME_UNKNOWN => {
                // A later poll can only take a still-unclaimed event. The owner
                // keeps any uncertain claim fenced against duplicate playback.
                if !reported_unknown {
                    writeln!(
                        output,
                        "Alarm claim outcome unknown; reader remains available."
                    )
                    .map_err(|error| error.to_string())?;
                    output.flush().map_err(|error| error.to_string())?;
                    reported_unknown = true;
                }
            }
            Err(error) => return Err(error),
        }
    }
}
