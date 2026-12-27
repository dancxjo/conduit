//! Recoverable publication into the installed Host's authoritative Body binding.
use super::super::{
    bounded_read, digest, read_installation, restrict_directory, write_bytes_atomic,
    write_json_atomic, BodyBinding, Installation,
};
use conduit_body::{BodyBiographyArchiveSegment, BodyBiographyEvidence, BodyLifecycleSession};
#[path = "state_admission_custody.rs"]
mod admission_custody;
use admission_custody::AdmissionUpdate;
#[path = "state_archive.rs"]
mod archive;
#[path = "state_execution_custody.rs"]
mod execution_custody;
#[path = "state_retention.rs"]
mod retention;
use retention::retain_inner;
#[path = "state_transaction.rs"]
mod transaction;
#[path = "state_workset_sources.rs"]
mod workset_sources;
#[cfg(test)]
use archive::archive_path;
use archive::{retain_archive_segments, validate_archive_segments, verify_retained_archive};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
pub(super) use workset_sources::captured as capture_workset_sources;
#[allow(unused_imports)]
// Source of CAS, not authorization; installed action remains separate.
pub(super) use workset_sources::retain_revision as retain_workset_revision;
#[allow(unused_imports)] // Owner revision action will select the complete transaction.
pub(super) use workset_sources::retain_session as retain_session_with_workset_sources;
pub(in crate::durable_host) use workset_sources::review_sources;
use workset_sources::SourceUpdate;
pub(super) use workset_sources::WorksetSources;
pub(super) const MAXIMUM_STATE: u64 = 2 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transaction {
    schema: String,
    biography: BodyBiographyEvidence,
    installation: Installation,
    #[serde(default)]
    last_execution: Option<serde_json::Value>,
    #[serde(default)]
    execution_custody: Option<execution_custody::Prepared>,
    #[serde(default)]
    admissions: Option<conduit_body::AdmissionManager>,
    #[serde(default)]
    admission_custody: Option<admission_custody::Prepared>,
    /// A checked source replacement travels with the matching biography.
    /// Older owner transactions did not carry source and remain replayable.
    #[serde(default)]
    source: Option<Vec<u8>>,
    #[serde(default)]
    workset_sources: Option<WorksetSources>,
    #[serde(default)]
    archives: Vec<BodyBiographyArchiveSegment>,
}

pub(super) fn recover(root: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    super::super::member_review::release::no_pending(root)?;
    super::super::arm_release::require_no_pending(root)?;
    let file = root.join("body/owner-transaction.json");
    let pending_transfer = match execution_custody::transfer_journal_path(root).symlink_metadata() {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.to_string()),
    };
    if pending_transfer {
        if file.exists() {
            return Err("owner append and execution transfer journals overlap".into());
        }
        let installation = read_installation(&root.join("installation.json"))?;
        let binding = installation
            .body_state
            .ok_or("execution transfer requires a retained Body")?;
        execution_custody::recover_transfer(root, &installation.host_id, &binding.body_id)?;
    }
    if !file.exists() {
        verify_retained_archive(root)?;
        return admission_custody::verify_retained(root);
    }
    let transaction: Transaction = serde_json::from_slice(&bounded_read(&file, MAXIMUM_STATE)?)
        .map_err(|e| format!("owner transaction invalid: {e}"))?;
    // The biography may already be new while installation still names the old
    // digest. Validate independent installation identity before replaying the
    // journal, then the ordinary reader validates the committed pair.
    let current: Installation =
        serde_json::from_slice(&bounded_read(&root.join("installation.json"), 64 * 1024)?)
            .map_err(|e| e.to_string())?;
    if current.schema != super::super::INSTALL_SCHEMA
        || current.host_id.is_empty()
        || !super::super::valid_digest(&current.release_bundle_sha256)
    {
        return Err("owner recovery installation identity is invalid".into());
    }
    if transaction.schema != "conduit.body/owner-transaction@1"
        || current.host_id != transaction.installation.host_id
        || current.release_bundle_sha256 != transaction.installation.release_bundle_sha256
    {
        return Err("owner transaction belongs to another installed Host".into());
    }
    if current.joined_body_state.is_some()
        || current
            .body_state
            .as_ref()
            .is_some_and(|binding| binding.body_id != transaction.biography.body_id.as_str())
    {
        return Err("owner transaction would replace another retained Body".into());
    }
    commit(root, &transaction)?;
    read_installation(&root.join("installation.json"))?;
    verify_retained_archive(root)?;
    admission_custody::verify_retained(root)?;
    fs::remove_file(file).map_err(|e| e.to_string())
}
fn commit(root: &Path, transaction: &Transaction) -> Result<(), String> {
    transaction
        .biography
        .validate()
        .map_err(|e| format!("invalid retained biography: {e:?}"))?;
    let bytes = serde_json::to_vec_pretty(&transaction.biography).map_err(|e| e.to_string())?;
    let binding = transaction
        .installation
        .body_state
        .as_ref()
        .ok_or("owner transaction lacks binding")?;
    if binding.body_id != transaction.biography.body_id.as_str()
        || binding.biography_sha256 != digest(&bytes)
        || Path::new(&binding.biography_path) != root.join("body/biography.json")
    {
        return Err("owner transaction biography identity differs".into());
    }
    workset_sources::validate_transaction(root, transaction)?;
    validate_archive_segments(root, &transaction.biography, &transaction.archives)?;
    // Journal replay preserves immutable outcomes before replacing current state.
    let migrated;
    let custody = if let Some(prepared) = &transaction.execution_custody {
        prepared
    } else {
        migrated = execution_custody::prepare(
            root,
            &transaction.installation.host_id,
            transaction.biography.body_id.as_str(),
            transaction.last_execution.as_ref(),
        )?;
        &migrated
    };
    custody.require_latest(transaction.last_execution.as_ref())?;
    execution_custody::commit(
        root,
        custody,
        &transaction.installation.host_id,
        transaction.biography.body_id.as_str(),
    )?;
    if let Some(manager) = &transaction.admissions {
        if manager.body_id != transaction.biography.body_id {
            return Err("admission manager differs from transaction Body".into());
        }
        if let Some(custody) = &transaction.admission_custody {
            admission_custody::commit(root, &transaction.installation.host_id, manager, custody)?;
        } else {
            admission_custody::verify(root, &transaction.installation.host_id, manager)?;
        }
    } else if transaction.admission_custody.is_some() {
        return Err("admission custody transaction lacks its manager".into());
    }
    if let Some(source) = &transaction.source {
        write_bytes_atomic(&root.join("body/source.conduit"), source)?;
    }
    workset_sources::commit(root, transaction)?;
    retain_archive_segments(root, &transaction.biography, &transaction.archives)?;
    write_bytes_atomic(&root.join("body/biography.json"), &bytes)?;
    if let Some(manager) = &transaction.admissions {
        // The installed Host's invitation entrance and its foreground owner
        // must consume the same single-use admission authority.
        write_json_atomic(&root.join("body/admission.json"), manager)?;
        let legacy = root.join("body/owner-admissions.json");
        if legacy.exists() {
            fs::remove_file(legacy).map_err(|error| error.to_string())?;
        }
    }
    write_json_atomic(&root.join("installation.json"), &transaction.installation)
}

#[cfg(test)]
pub(super) fn retain(
    root: &Path,
    biography: &BodyBiographyEvidence,
    last_execution: Option<&serde_json::Value>,
    admissions: Option<&conduit_body::AdmissionManager>,
) -> Result<(), String> {
    retain_with_source(root, biography, last_execution, admissions, None)
}

pub(super) fn retain_with_source(
    root: &Path,
    biography: &BodyBiographyEvidence,
    last_execution: Option<&serde_json::Value>,
    admissions: Option<&conduit_body::AdmissionManager>,
    source: Option<&[u8]>,
) -> Result<(), String> {
    retain_with_source_and_todo_selection(root, biography, last_execution, admissions, source, None)
}

#[cfg(test)]
pub(super) fn retain_with_archives(
    root: &Path,
    biography: &BodyBiographyEvidence,
    archives: &[BodyBiographyArchiveSegment],
    last_execution: Option<&serde_json::Value>,
    admissions: Option<&conduit_body::AdmissionManager>,
) -> Result<(), String> {
    retain_inner(
        root,
        biography,
        last_execution,
        admissions.into(),
        None.into(),
        None,
        archives,
    )
}

/// Publish one lifecycle session and its archive obligation in the same
/// recoverable owner transaction. The in-memory obligation is acknowledged
/// only after the retained archive chain and active biography are durable.
pub(super) fn retain_session(
    root: &Path,
    session: &mut BodyLifecycleSession,
    last_execution: Option<&serde_json::Value>,
    admissions: Option<&conduit_body::AdmissionManager>,
    source: Option<&[u8]>,
    todo_selection: Option<&super::super::selected_todo::Selection>,
) -> Result<(), String> {
    let head = session
        .pending_archives()
        .last()
        .map(|segment| segment.digest);
    retain_inner(
        root,
        session.evidence(),
        last_execution,
        admissions.into(),
        source.into(),
        todo_selection,
        session.pending_archives(),
    )?;
    if let Some(head) = head {
        session
            .acknowledge_archives(head)
            .map_err(|error| format!("acknowledge committed biography archive: {error:?}"))?;
    }
    Ok(())
}

/// One owner transaction changes the resident Plot and installed Host's exact
/// Todo selection together. A partial replay cannot pair the next Source with
/// the previous generation or vice versa.
pub(super) fn retain_with_source_and_todo_selection(
    root: &Path,
    biography: &BodyBiographyEvidence,
    last_execution: Option<&serde_json::Value>,
    admissions: Option<&conduit_body::AdmissionManager>,
    source: Option<&[u8]>,
    todo_selection: Option<&super::super::selected_todo::Selection>,
) -> Result<(), String> {
    retain_inner(
        root,
        biography,
        last_execution,
        admissions.into(),
        source.into(),
        todo_selection,
        &[],
    )
}

pub(super) fn retire_admissions(
    root: &Path,
    session: &mut BodyLifecycleSession,
    last_execution: Option<&serde_json::Value>,
    manager: &conduit_body::AdmissionManager,
) -> Result<conduit_body::AdmissionManager, String> {
    admission_custody::retire(root, session, last_execution, manager)
}

fn validate_source(biography: &BodyBiographyEvidence, source: &[u8]) -> Result<(), String> {
    if source.len() > super::MAXIMUM_SOURCE as usize {
        return Err("owner source storage bound exhausted".into());
    }
    let text = std::str::from_utf8(source)
        .map_err(|_| "owner transaction source is not UTF-8".to_string())?;
    let checked = crate::plot_source::parse(text)?.expand_entry_for_authoring()?;
    let resident = conduit_body::ResidentPlot::new(
        checked.expanded.source_document_id,
        checked.expanded.checked_plot_id,
    );
    if !biography.body.workset.plots().contains(&resident) {
        return Err("owner transaction source differs from the retained workset".into());
    }
    Ok(())
}
pub(super) fn load(root: &Path) -> Result<Option<BodyBiographyEvidence>, String> {
    recover(root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    if installation.joined_body_state.is_some() {
        return Err("a joined Host cannot birth or own another Body".into());
    }
    let Some(binding) = installation.body_state else {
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

/// Retained execution is historical evidence, never an instruction to restart a Play.
pub(super) fn execution(root: &Path) -> Result<Option<serde_json::Value>, String> {
    recover(root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    let Some(binding) = &installation.body_state else {
        return Ok(None);
    };
    execution_custody::latest(root, &installation.host_id, &binding.body_id)
}

/// Continuity keys are retained with the same recoverable biography transaction.
pub(super) fn admissions(
    root: &Path,
    body: &conduit_body::BodyId,
) -> Result<Option<conduit_body::AdmissionManager>, String> {
    let path = root.join("body/admission.json");
    let legacy = root.join("body/owner-admissions.json");
    if !path.exists() && !legacy.exists() {
        return Ok(None);
    }
    let read = |path: &Path| -> Result<conduit_body::AdmissionManager, String> {
        serde_json::from_slice(&bounded_read(path, MAXIMUM_STATE)?).map_err(|e| e.to_string())
    };
    let manager = if path.exists() {
        let current = read(&path)?;
        if legacy.exists() && read(&legacy)? != current {
            return Err("owner and installed Host admission authorities conflict".into());
        }
        current
    } else {
        read(&legacy)?
    };
    if &manager.body_id != body {
        return Err("retained admissions belong to another Body".into());
    }
    Ok(Some(manager))
}

#[cfg(test)]
#[path = "state_archive_tests.rs"]
mod archive_tests;

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;

/// Finite retrospective receipts, never instructions to execute historical work.
pub(super) fn execution_history(root: &Path) -> Result<serde_json::Value, String> {
    recover(root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    let Some(binding) = &installation.body_state else {
        return Err("execution custody requires a retained Body".into());
    };
    execution_custody::history(root, &installation.host_id, &binding.body_id)
}
#[cfg(target_os = "linux")]
pub(super) fn find_execution_receipt(
    root: &Path,
    matches: impl Fn(&serde_json::Value) -> bool,
) -> Result<Option<serde_json::Value>, String> {
    recover(root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    let binding = installation
        .body_state
        .as_ref()
        .ok_or("execution custody requires a retained Body")?;
    execution_custody::find_receipt(root, &installation.host_id, &binding.body_id, matches)
}
pub(super) fn require_execution_capacity(root: &Path) -> Result<(), String> {
    require_execution_capacity_for(root, 1)
}
pub(crate) fn require_execution_capacity_for(root: &Path, outcomes: usize) -> Result<(), String> {
    recover(root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    let binding = installation
        .body_state
        .as_ref()
        .ok_or("execution custody requires a retained Body")?;
    execution_custody::require_capacity(root, &installation.host_id, &binding.body_id, outcomes)
}
fn new_play_started(root: &Path, biography: &BodyBiographyEvidence) -> Result<bool, String> {
    let file = root.join("body/biography.json");
    let previous: Option<BodyBiographyEvidence> = if file.exists() {
        Some(
            serde_json::from_slice(&bounded_read(&file, MAXIMUM_STATE)?)
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let old: std::collections::BTreeSet<_> = previous
        .iter()
        .flat_map(|b| &b.wakes)
        .flat_map(|w| &w.plans)
        .filter_map(|p| p.active_play_id.as_ref())
        .collect();
    Ok(biography
        .wakes
        .iter()
        .flat_map(|w| &w.plans)
        .filter_map(|p| p.active_play_id.as_ref())
        .any(|play| !old.contains(play)))
}

/// Publish one reviewed stopped Source/equipment transition in the existing WAL.
#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
pub(super) fn retain_residence_revision(
    root: &Path,
    session: &mut BodyLifecycleSession,
    expected: &BodyBiographyEvidence,
    sources: &WorksetSources,
    last_execution: Option<&serde_json::Value>,
    admissions: Option<&conduit_body::AdmissionManager>,
    prior: &crate::durable_host::selected_host_configuration::Selection,
    replacement: &crate::durable_host::selected_host_configuration::Selection,
) -> Result<(), String> {
    if session.realization().is_some() {
        return Err("residence transition has an active realization".into());
    }
    let head = session
        .pending_archives()
        .last()
        .map(|segment| segment.digest);
    retention::retain_selected(
        root,
        session.evidence(),
        last_execution,
        admissions.into(),
        SourceUpdate::Revision(sources, expected),
        None,
        session.pending_archives(),
        Some(retention::ResidenceUpdate {
            expected: prior,
            replacement,
        }),
    )?;
    if let Some(head) = head {
        session
            .acknowledge_archives(head)
            .map_err(|e| format!("acknowledge residence archives: {e:?}"))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "state_execution_custody_tests.rs"]
mod execution_custody_tests;

#[cfg(test)]
#[path = "state_admission_custody_tests.rs"]
mod admission_custody_tests;

#[cfg(target_os = "linux")]
pub(super) fn retire_execution_prefix(
    root: &Path,
    prefix: usize,
    expected_index: Option<&str>,
) -> Result<serde_json::Value, String> {
    recover(root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    let binding = installation
        .body_state
        .ok_or("execution transfer requires a retained Body")?;
    execution_custody::retire_prefix(
        root,
        &installation.host_id,
        &binding.body_id,
        prefix,
        expected_index,
    )
}
