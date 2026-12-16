//! Bounded installation decoding and identity validation before use or explicit repair.
use super::{
    bounded_read, digest, membership, selected_speech, selected_todo, valid_digest, Installation,
    INSTALL_SCHEMA,
};
use std::path::Path;

pub(super) fn read_installation(path: &Path) -> Result<Installation, String> {
    read_with_biography(path, false, false, false)
}

/// The running owner's control response supplies live biography truth.
/// Offline status still verifies the exact retained biography before use.
pub(super) fn read_installation_for_body_status(path: &Path) -> Result<Installation, String> {
    read(path, false, false, false)
}

pub(super) fn read_installation_for_equipment_change(
    path: &Path,
    change: &selected_speech::Change,
    todo_change: &selected_todo::Change,
) -> Result<Installation, String> {
    read_with_biography(
        path,
        matches!(
            change,
            selected_speech::Change::Replace(_) | selected_speech::Change::Remove
        ),
        matches!(
            todo_change,
            selected_todo::Change::Replace(_) | selected_todo::Change::Remove
        ),
        false,
    )
}

pub(super) fn read_for_configuration_change(path: &Path) -> Result<Installation, String> {
    read_with_biography(path, false, false, true)
}

fn read_with_biography(
    path: &Path,
    explicit_reselection: bool,
    explicit_todo_reselection: bool,
    explicit_configuration_reselection: bool,
) -> Result<Installation, String> {
    let value = read(
        path,
        explicit_reselection,
        explicit_todo_reselection,
        explicit_configuration_reselection,
    )?;
    if let Some(binding) = &value.body_state {
        read_checked_biography(binding)?;
    }
    Ok(value)
}

pub(super) fn read_checked_biography(binding: &super::BodyBinding) -> Result<Vec<u8>, String> {
    let bytes = bounded_read(Path::new(&binding.biography_path), 2 * 1024 * 1024)?;
    if digest(&bytes) != binding.biography_sha256 {
        return Err("retained body biography identity is invalid or stale".into());
    }
    Ok(bytes)
}

fn read(
    path: &Path,
    explicit_reselection: bool,
    explicit_todo_reselection: bool,
    explicit_configuration_reselection: bool,
) -> Result<Installation, String> {
    let value = read_record(path)?;
    if let Some(selection) = &value.selected_speech {
        if explicit_reselection {
            selection.validate_for_reselection()?;
        } else {
            selection.validate()?;
        }
    }
    if let Some(selection) = &value.selected_model {
        selection.validate()?;
    }
    if let Some(selection) = &value.selected_todo_checkpoint {
        if explicit_todo_reselection {
            selection.validate_for_reselection()?;
        } else {
            selection.validate()?;
        }
    }
    if !explicit_configuration_reselection {
        if let Some(selection) = &value.selected_host_configuration {
            selection.validate()?;
            if !explicit_reselection {
                selection.validate_speech_overlap(value.selected_speech.as_ref())?;
            }
        }
    }
    if value.body_state.as_ref().is_some_and(|binding| {
        binding.body_id.is_empty() || !valid_digest(&binding.biography_sha256)
    }) {
        return Err("retained body biography identity is invalid or stale".into());
    }
    if value.body_state.is_some() && value.joined_body_state.is_some() {
        return Err("installed host cannot own and join different Body state".into());
    }
    if let Some(binding) = &value.joined_body_state {
        if !valid_digest(&binding.credential_sha256) {
            return Err("retained body membership credential is invalid or stale".into());
        }
        membership::validate(binding, &value)?;
    }
    Ok(value)
}

// A running member already initialized its checked equipment for the current
// Boot. Control requests reread the private membership binding, while the
// caller separately matches the credential to the actual Boot advertisement.
pub(super) fn read_running_member_installation(path: &Path) -> Result<Installation, String> {
    let value = read_record(path)?;
    if value.body_state.is_some() || value.joined_body_state.is_none() {
        return Err("running member has no exclusive retained join binding".into());
    }
    Ok(value)
}

fn read_record(path: &Path) -> Result<Installation, String> {
    let bytes = bounded_read(path, 64 * 1024)?;
    let value: Installation =
        serde_json::from_slice(&bytes).map_err(|error| format!("installation state: {error}"))?;
    if value.schema != INSTALL_SCHEMA
        || value.host_id.is_empty()
        || !valid_digest(&value.release_bundle_sha256)
    {
        return Err("installation state is invalid".into());
    }
    Ok(value)
}
