//! Review and persist exact installed equipment selections.
use super::*;

pub(super) fn install_with_equipment(
    manifest: &Path,
    state_dir: &Path,
    speech_change: selected_speech::Change,
    model_change: selected_model::Change,
    todo_change: selected_todo::Change,
) -> Result<InstalledHostIdentity, String> {
    let installation = install_configured_with_todo(
        manifest,
        state_dir,
        speech_change,
        model_change,
        todo_change,
    )?;
    Ok(InstalledHostIdentity {
        host_id: installation.host_id,
        release_bundle_sha256: installation.release_bundle_sha256,
    })
}

#[cfg(test)]
pub(super) fn install_configured(
    manifest_path: &Path,
    state_dir: &Path,
    speech_change: selected_speech::Change,
    model_change: selected_model::Change,
) -> Result<Installation, String> {
    install_configured_with_todo(
        manifest_path,
        state_dir,
        speech_change,
        model_change,
        selected_todo::Change::Preserve,
    )
}

pub(super) fn install_configured_with_todo(
    manifest_path: &Path,
    state_dir: &Path,
    speech_change: selected_speech::Change,
    model_change: selected_model::Change,
    todo_change: selected_todo::Change,
) -> Result<Installation, String> {
    if !cfg!(any(
        target_os = "linux",
        target_os = "macos",
        all(windows, target_arch = "x86_64")
    )) {
        return Err(UNSUPPORTED_SERVICE_CARRIER.into());
    }

    let manifest_bytes = bounded_read(manifest_path, 256 * 1024)?;
    let manifest: ReleaseManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| format!("release manifest: {error}"))?;
    validate_manifest(&manifest)?;
    let bundle_dir = manifest_path
        .parent()
        .ok_or_else(|| "release manifest has no bundle directory".to_string())?;
    for file in &manifest.files {
        verify_release_file(bundle_dir, file)?;
    }

    let arm = arm_release::Reviewed::validate(bundle_dir, &manifest)?;

    let arm_state = if arm.is_some() {
        Some(arm_release::prepare_state_directory(state_dir)?)
    } else {
        None
    };
    #[cfg(windows)]
    let _private_state = windows_state::open_or_create(state_dir)
        .map_err(|error| format!("create or verify Windows durable state: {error}"))?;
    #[cfg(not(windows))]
    if arm_state.is_none() {
        fs::create_dir_all(state_dir)
            .map_err(|error| format!("create state directory: {error}"))?;
        restrict_directory(state_dir)?;
    }
    let state_dir = arm_state.as_deref().unwrap_or(state_dir);
    let _claim = owner_lock::claim(state_dir)?;
    #[cfg(target_os = "linux")]
    super::member_review::release::no_pending(state_dir)?;
    let _arm_locks = if let Some(arm) = &arm {
        let locks = (
            owner_lock::acquire(state_dir)?,
            owner_lock::body(state_dir)?,
        );
        arm_release::recover(arm, state_dir, &manifest)?;
        Some(locks)
    } else {
        arm_release::require_no_pending(state_dir)?;
        None
    };
    crate::durable_host_control::ensure_secret(state_dir)?;
    let install_path = state_dir.join("installation.json");
    let existing = if install_path.exists() {
        Some(read_installation_for_equipment_change(
            &install_path,
            &speech_change,
            &todo_change,
        )?)
    } else {
        None
    };
    if existing
        .as_ref()
        .is_some_and(|i| i.schema != INSTALL_SCHEMA)
    {
        return Err("complete reserved Join before changing the release".into());
    }
    if let (Some(arm), Some(prior)) = (&arm, &existing) {
        arm.predecessor(state_dir, prior)?;
    }
    let executable = manifest
        .files
        .iter()
        .find(|file| {
            if arm.is_some() {
                file.path == "conduit-linux-aarch64"
            } else {
                file.path.starts_with("conduit-") && !file.path.contains("tour")
            }
        })
        .ok_or_else(|| "release has no installed Conduit product executable".to_string())?;
    let retained_manifest = arm
        .as_ref()
        .map(|arm| (arm.manifest_name(), manifest_bytes.as_slice()));
    let release_dir =
        install_immutable_release(bundle_dir, state_dir, &manifest, retained_manifest)?;
    let product_executable = release_dir.join(
        Path::new(&executable.path)
            .file_name()
            .ok_or_else(|| "product executable name is invalid".to_string())?,
    );
    if arm.is_none() {
        make_executable(&product_executable)?;
    }
    let host_id = existing
        .as_ref()
        .map(|value| value.host_id.clone())
        .unwrap_or_else(|| fresh_identity("host/installed", &manifest.bundle_sha256));
    let retained_selection = match speech_change {
        selected_speech::Change::Preserve => existing
            .as_ref()
            .and_then(|value| value.selected_speech.clone()),
        selected_speech::Change::Replace(selection) => {
            selection.validate()?;
            Some(*selection)
        }
        selected_speech::Change::Remove => None,
    };
    let retained_model = match model_change {
        selected_model::Change::Preserve => existing
            .as_ref()
            .and_then(|value| value.selected_model.clone()),
        selected_model::Change::Replace(selection) => {
            selection.validate()?;
            Some(*selection)
        }
        selected_model::Change::Remove => None,
    };
    let retained_todo = match todo_change {
        selected_todo::Change::Preserve => existing
            .as_ref()
            .and_then(|value| value.selected_todo_checkpoint.clone()),
        selected_todo::Change::Replace(selection) => {
            selection.validate()?;
            Some(selection)
        }
        selected_todo::Change::Remove => None,
    };
    let retained_configuration = existing
        .as_ref()
        .and_then(|value| value.selected_host_configuration.clone());
    if let Some(configuration) = &retained_configuration {
        configuration.validate_speech_overlap(retained_selection.as_ref())?;
    }
    let installation = Installation {
        schema: INSTALL_SCHEMA.into(),
        host_id,
        release_source_identity: manifest.source_identity,
        release_bundle_sha256: manifest.bundle_sha256,
        product_executable: product_executable.display().to_string(),
        body_state: existing.as_ref().and_then(|value| value.body_state.clone()),
        joined_body_state: existing
            .as_ref()
            .and_then(|value| value.joined_body_state.clone()),
        selected_speech: retained_selection,
        selected_model: retained_model,
        selected_todo_checkpoint: retained_todo,
        selected_host_configuration: retained_configuration,
    };
    if arm.is_some() {
        arm_release::commit(state_dir, &installation, existing.as_ref())?;
    } else {
        write_json_atomic(&install_path, &installation)?;
        #[cfg(not(windows))]
        write_service_definition(state_dir, &installation)?;
    }
    Ok(installation)
}

#[cfg(all(
    test,
    not(any(
        target_os = "linux",
        target_os = "macos",
        all(windows, target_arch = "x86_64")
    ))
))]
mod tests {
    use super::*;

    #[test]
    fn unsupported_service_install_preserves_the_destination() {
        let directory =
            std::env::temp_dir().join(fresh_identity("conduit-service-test", "unsupported"));
        let state = directory.join("state");
        let result = install_configured_with_todo(
            &directory.join("release.json"),
            &state,
            selected_speech::Change::Preserve,
            selected_model::Change::Preserve,
            selected_todo::Change::Preserve,
        );

        assert_eq!(result.err().as_deref(), Some(UNSUPPORTED_SERVICE_CARRIER));
        assert!(!state.exists());
    }
}
