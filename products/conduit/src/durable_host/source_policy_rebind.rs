//! Rebind only the installed identity fields of the selected compiler policy.
use super::*;
use conduit::source_check_worker::{prepare_policy_rebind, SourceCheckPolicyRebind};
use std::{io::Write, os::unix::fs::OpenOptionsExt};

pub(super) fn run(
    directory: &Path,
    expected_policy_sha256: &str,
    previous_release: &str,
    previous_configuration: &str,
) -> Result<(), String> {
    let root = directory
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let _host = owner_lock::acquire(&root)?;
    let _body = owner_lock::body(&root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    let body = installation
        .body_state
        .as_ref()
        .ok_or("Source policy requires a retained owner Body")?;
    if installation.joined_body_state.is_some() {
        return Err("a joined Host cannot rebind the owner Source policy".into());
    }
    let selected = installation
        .selected_host_configuration
        .as_ref()
        .ok_or("Source policy requires a checked installed configuration")?;
    let checked = selected.checked()?;
    let image = selected
        .host_image()
        .ok_or("Source policy requires the exact installed IMAGE")?;
    let bytes = prepare_policy_rebind(SourceCheckPolicyRebind {
        root: &root,
        host: &installation.host_id.as_str().into(),
        body: &body.body_id,
        expected_policy_sha256,
        current_release_bundle_sha256: previous_release,
        current_configuration_id: previous_configuration,
        new_release_bundle_sha256: &installation.release_bundle_sha256,
        checked: &checked,
        image,
    })?;
    let destination = root.join("source-check-selection.json");
    let temporary = root.join(format!(
        ".source-check-selection.{}.tmp",
        std::process::id()
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)
        .map_err(|error| error.to_string())?;
    let published = (|| {
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, &destination)?;
        fs::File::open(&root)?.sync_all()
    })();
    if let Err(error) = published {
        let _ = fs::remove_file(&temporary);
        return Err(format!("Source policy rebind publication: {error}"));
    }
    println!("rebound selected Source policy to the installed release and configuration");
    Ok(())
}
