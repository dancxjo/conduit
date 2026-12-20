//! Checked reads of the installed owner's retained lifecycle basis.
use super::*;

pub(in super::super) fn load(root: &Path) -> Result<Option<BodyBiographyEvidence>, String> {
    recover(root)?;
    biography(&read_installation(&root.join("installation.json"))?)
}

fn biography(installation: &Installation) -> Result<Option<BodyBiographyEvidence>, String> {
    if installation.joined_body_state.is_some() {
        return Err("a joined Host cannot birth or own another Body".into());
    }
    let Some(binding) = &installation.body_state else {
        return Ok(None);
    };
    let bytes = bounded_read(Path::new(&binding.biography_path), MAXIMUM_STATE)?;
    if digest(&bytes) != binding.biography_sha256 {
        return Err("retained biography digest differs".into());
    }
    let biography: BodyBiographyEvidence =
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    biography
        .validate()
        .map_err(|e| format!("invalid retained biography: {e:?}"))?;
    if biography.body_id.as_str() != binding.body_id {
        return Err("retained Body identity differs".into());
    }
    Ok(Some(biography))
}

pub(crate) fn require_execution_capacity_for(root: &Path, outcomes: usize) -> Result<(), String> {
    recover(root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    require_capacity(root, &installation, outcomes)
}

/// Read the original Body and check room for terminal evidence from the
/// same recovered installation, before opening the cohort's Source files.
pub(in super::super) fn load_with_execution_capacity(
    root: &Path,
    outcomes: usize,
) -> Result<BodyBiographyEvidence, String> {
    recover(root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    require_capacity(root, &installation, outcomes)?;
    biography(&installation)?.ok_or_else(|| "execution custody requires a retained Body".into())
}

fn require_capacity(
    root: &Path,
    installation: &Installation,
    outcomes: usize,
) -> Result<(), String> {
    let binding = installation
        .body_state
        .as_ref()
        .ok_or("execution custody requires a retained Body")?;
    execution_custody::require_capacity(root, &installation.host_id, &binding.body_id, outcomes)
}
