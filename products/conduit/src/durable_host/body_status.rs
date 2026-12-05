//! Exact read-only Body status from the live owner or retained biography.
use super::{installation_read, membership, observe_current_runtime};
use std::path::Path;

pub(crate) fn run(state_dir: &Path, json: bool) -> Result<(), String> {
    let installation =
        installation_read::read_installation_for_body_status(&state_dir.join("installation.json"))?;
    if let Some(binding) = &installation.joined_body_state {
        return membership::status(state_dir, &installation, binding, json);
    }
    let runtime = observe_current_runtime(state_dir, &installation)?;
    if let Some(runtime) = runtime {
        let truth = crate::durable_host_control::inspect_owned_body(state_dir)?;
        if truth["host"]["host_id"].as_str() != Some(runtime.host_id.as_str())
            || truth["host"]["boot_id"].as_str() != Some(runtime.boot_id.as_str())
            || installation.body_state.as_ref().is_some_and(|binding| {
                truth["biography"]["body_id"].as_str() != Some(binding.body_id.as_str())
            })
        {
            return Err("live Body status differs from the current installed owner".into());
        }
        if json {
            println!("{}", truth);
        } else {
            println!(
                "Body {}",
                truth["biography"]["body_id"].as_str().unwrap_or("unknown")
            );
            println!(
                "current Host {} Boot {}",
                truth["host"]["host_id"].as_str().unwrap_or("unknown"),
                truth["host"]["boot_id"].as_str().unwrap_or("unknown")
            );
            println!("state {}", truth["biography"]["body"]["state"]);
            println!(
                "members {}",
                truth["biography"]["membership"]["parts"]
                    .as_array()
                    .map_or(0, Vec::len)
            );
            println!("remote carrier availability unobserved");
        }
        return Ok(());
    }
    let binding = installation
        .body_state
        .as_ref()
        .ok_or("this installed host has no current body")?;
    let biography_bytes = installation_read::read_checked_biography(binding)?;
    let biography: conduit_body::BodyBiographyEvidence =
        serde_json::from_slice(&biography_bytes)
            .map_err(|error| format!("retained body biography: {error}"))?;
    biography
        .validate()
        .map_err(|error| format!("retained body biography refused: {error:?}"))?;
    if biography.body_id.as_str() != binding.body_id {
        return Err("retained body biography belongs to another body".into());
    }
    let present_parts = biography
        .membership
        .parts
        .iter()
        .filter(|part| part.current.is_some())
        .count();
    if json {
        println!(
            "{}",
            serde_json::json!({
                "schema": "conduit.body/installed-status@1",
                "body_id": binding.body_id,
                "biography_sha256": binding.biography_sha256,
                "biography_path": binding.biography_path,
                "host_id": installation.host_id,
                "boot_id": null,
                "offer_generation": null,
                "presence": "installed-offline",
                "member_count": biography.membership.parts.len(),
                "present_member_count": present_parts,
                "present_member_count_basis": "retained-membership-snapshot",
                "remote_carrier_availability": "unobserved",
            })
        );
    } else {
        println!("Body {}", binding.body_id);
        println!("biography {}", binding.biography_sha256);
        println!(
            "Host {} is installed but not observed running",
            installation.host_id
        );
        println!(
            "members {} ({} last recorded present; remote carrier availability unobserved)",
            biography.membership.parts.len(),
            present_parts
        );
    }
    Ok(())
}
