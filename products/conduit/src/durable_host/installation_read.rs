//! Bounded installation decoding and identity validation before use or explicit repair.
use super::{
    INSTALL_SCHEMA, Installation, bounded_read, digest, membership, selected_speech, selected_todo,
    valid_digest,
};
use sha2::{Digest, Sha256};
use std::path::Path;

pub(super) fn read_installation(path: &Path) -> Result<Installation, String> {
    read_with_biography(path, false, false, false)
}

/// The running owner's control response supplies live biography truth.
/// Offline status still verifies the exact retained biography before use.
pub(super) fn read_installation_for_body_status(path: &Path) -> Result<Installation, String> {
    read(path, false, false, false, None)
}

/// A checked Workset proposal uses retained Body evidence and has no Host
/// equipment admission. The caller verifies the bound biography before use.
pub(super) fn read_installation_for_workset_proposal(path: &Path) -> Result<Installation, String> {
    read(path, false, false, true, None)
}

pub(in crate::durable_host) fn read_installation_for_member_drive(
    path: &Path,
    checked_image: &mut Option<[u8; 32]>,
) -> Result<Installation, String> {
    let value = read(path, false, false, false, Some(checked_image))?;
    if let Some(binding) = &value.body_state {
        read_checked_biography(binding)?;
    }
    Ok(value)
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
        None,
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
    checked_image: Option<&mut Option<[u8; 32]>>,
) -> Result<Installation, String> {
    let bytes = bounded_read(path, 64 * 1024)?;
    let value: Installation =
        serde_json::from_slice(&bytes).map_err(|error| format!("installation state: {error}"))?;
    if value.schema != INSTALL_SCHEMA
        || value.host_id.is_empty()
        || !valid_digest(&value.release_bundle_sha256)
    {
        return Err("installation state is invalid".into());
    }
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
    // These selections only validate declaration structure here. The selected
    // Host Calls still check their own executable and physical equipment.
    let image_digest: Option<[u8; 32]> = checked_image.as_ref().and_then(|_| {
        let selection = value.selected_host_configuration.as_ref()?;
        let image = selection.host_image()?;
        (!selection.has_residence_source()
            && image
                .manifest
                .base_selections
                .iter()
                .all(|base| member_drive_may_reuse_image_check(&base.kind, &base.driver)))
        .then(|| Sha256::digest(&bytes).into())
    });
    let image_already_checked =
        image_digest.is_some() && checked_image.as_deref() == Some(&image_digest);
    if !explicit_configuration_reselection && !image_already_checked {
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
    if let Some(checked_image) = checked_image {
        *checked_image = image_digest;
    }
    Ok(value)
}

// The exact declarative display, preference and passive Bases below can
// reuse Source-to-IMAGE validation across byte-identical installation reads.
// Equipment observation and current membership still use their own checks.
fn member_drive_may_reuse_image_check(kind: &str, driver: &str) -> bool {
    matches!(
        kind,
        "timer/monotonic" | "speech/recognizer" | conduit_std_offers::OLLAMA_BASE_KIND
    ) || matches!(
        (kind, driver),
        (
            "audio/microphone",
            conduit_std_offers::MICROPHONE_CLIP_IMPLEMENTATION
                | conduit_std_offers::CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION
        ) | (
            "audio/speaker",
            conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
        ) | (
            conduit_std_offers::RYAN_SYNTHESIZER_BASE_KIND,
            conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION
        ) | (
            "serial/text",
            "raspberry-pi-os/serial@1" | "hosted/serial@1"
        ) | ("storage/protected-file", "hosted/protected-file@1")
            | ("display/scanout", "display/linear-framebuffer@1")
            | (
                "locale/regional-preferences",
                "hosted/linux-regional-preferences@1"
            )
            | (
                "viewer/visual-preferences",
                "hosted/native-visual-preferences@1"
            )
    )
}

#[cfg(test)]
#[test]
fn member_drive_reuses_the_audio_image_check_with_only_exact_passive_bases() {
    assert!(member_drive_may_reuse_image_check(
        "serial/text",
        "raspberry-pi-os/serial@1"
    ));
    assert!(member_drive_may_reuse_image_check(
        "storage/protected-file",
        "hosted/protected-file@1"
    ));
    assert!(!member_drive_may_reuse_image_check(
        "serial/text",
        "raspberry-pi-os/serial@2"
    ));
    assert!(!member_drive_may_reuse_image_check(
        "storage/protected-file",
        "raspberry-pi-os/serial@1"
    ));
    for (kind, driver) in [
        ("display/scanout", "display/linear-framebuffer@1"),
        (
            "locale/regional-preferences",
            "hosted/linux-regional-preferences@1",
        ),
        (
            "viewer/visual-preferences",
            "hosted/native-visual-preferences@1",
        ),
    ] {
        assert!(member_drive_may_reuse_image_check(kind, driver));
        assert!(!member_drive_may_reuse_image_check(
            kind,
            "unknown/driver@1"
        ));
    }
    assert!(!member_drive_may_reuse_image_check(
        "display/scanout",
        "hosted/serial@1"
    ));
}
