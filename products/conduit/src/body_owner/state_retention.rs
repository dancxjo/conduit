//! Bounded preparation and journal publication for one Owner transaction.
use super::*;

pub(super) fn retain_inner(
    root: &Path,
    biography: &BodyBiographyEvidence,
    last_execution: Option<&serde_json::Value>,
    admissions: AdmissionUpdate<'_>,
    source: SourceUpdate<'_>,
    todo_selection: Option<&crate::durable_host::selected_todo::Selection>,
    archives: &[BodyBiographyArchiveSegment],
) -> Result<(), String> {
    retain_selected(
        root,
        biography,
        last_execution,
        admissions,
        source,
        todo_selection,
        archives,
        None,
    )
}

/// Only the reviewed stopped residence action supplies a replacement; ordinary
/// session retention cannot switch an initialized workset's equipment.
pub(super) struct ResidenceUpdate<'a> {
    pub(super) expected: &'a crate::durable_host::selected_host_configuration::Selection,
    pub(super) replacement: &'a crate::durable_host::selected_host_configuration::Selection,
}
#[allow(clippy::too_many_arguments)]
pub(super) fn retain_selected(
    root: &Path,
    biography: &BodyBiographyEvidence,
    last_execution: Option<&serde_json::Value>,
    admissions: AdmissionUpdate<'_>,
    source: SourceUpdate<'_>,
    todo_selection: Option<&crate::durable_host::selected_todo::Selection>,
    archives: &[BodyBiographyArchiveSegment],
    residence: Option<ResidenceUpdate<'_>>,
) -> Result<(), String> {
    recover(root)?;
    source.validate_transition(root, biography)?;
    validate_archive_segments(root, biography, archives)?;
    source.validate(root, biography)?;
    if serde_json::to_vec(&last_execution)
        .map_err(|e| e.to_string())?
        .len()
        > 128 * 1024
    {
        return Err("owner execution receipt storage bound exhausted".into());
    }
    biography
        .validate()
        .map_err(|e| format!("invalid biography: {e:?}"))?;
    let bytes = serde_json::to_vec_pretty(biography).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAXIMUM_STATE / 2 {
        return Err("owner biography storage bound exhausted".into());
    }
    let mut installation = read_installation(&root.join("installation.json"))?;
    if let Some(update) = residence {
        if installation.selected_host_configuration.as_ref() != Some(update.expected)
            || todo_selection.is_some()
        {
            return Err("residence replacement differs from the locked current selection".into());
        }
        update.replacement.validate()?;
        installation.selected_host_configuration = Some(update.replacement.clone());
    }
    if let Some(selection) = todo_selection {
        selection.validate()?;
        let prior = installation
            .selected_todo_checkpoint
            .as_ref()
            .ok_or("owner transaction has no installed Todo selection")?;
        if prior.root() != selection.root()
            || prior.content().identity != selection.content().identity
            || prior.content().version == selection.content().version
        {
            return Err("owner transaction changed the wrong Todo residence".into());
        }
        installation.selected_todo_checkpoint = Some(selection.clone());
    }
    if installation.body_state.is_none()
        && !crate::durable_host::claim::birth_open(root, &installation)?
    {
        return Err("Host reserved for explicit Join".into());
    }
    if installation.joined_body_state.is_some()
        || installation
            .body_state
            .as_ref()
            .is_some_and(|b| b.body_id != biography.body_id.as_str())
    {
        return Err("installed Host already belongs to another Body".into());
    }
    let directory = root.join("body");
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    restrict_directory(&directory)?;
    installation.body_state = Some(BodyBinding {
        body_id: biography.body_id.as_str().into(),
        biography_sha256: digest(&bytes),
        biography_path: directory.join("biography.json").display().to_string(),
    });
    // Installation has its own reader frame, independent of the larger WAL.
    // Check the exact pretty encoding used by commit after the binding update.
    let mut installation_frame = [0u8; 64 * 1024];
    serde_json::to_writer_pretty(
        std::io::Cursor::new(installation_frame.as_mut_slice()),
        &installation,
    )
    .map_err(|_| "installed Host selection exceeds retained installation bound")?;
    if new_play_started(root, biography)? {
        execution_custody::require_capacity(
            root,
            &installation.host_id,
            biography.body_id.as_str(),
            1,
        )?;
    }
    let execution_custody = execution_custody::prepare(
        root,
        &installation.host_id,
        biography.body_id.as_str(),
        last_execution,
    )?;
    let transaction = transaction::View {
        schema: "conduit.body/owner-transaction@1",
        biography,
        installation: &installation,
        last_execution,
        execution_custody: Some(&execution_custody),
        admissions: admissions.manager,
        admission_custody: admissions.custody.as_ref(),
        source: source.single(),
        workset_sources: source.workset(),
        archives,
    };
    if serde_json::to_vec(&transaction)
        .map_err(|e| e.to_string())?
        .len() as u64
        > MAXIMUM_STATE
    {
        return Err("owner transaction storage bound exhausted".into());
    }
    write_json_atomic(&directory.join("owner-transaction.json"), &transaction)?;
    recover(root)
}

#[test]
fn installation_binding_growth_refuses_before_journal_and_preserves_readable_tuple() {
    let (root, biography) = super::execution_custody_tests::fixture();
    let path = root.join("installation.json");
    let mut installation = read_installation(&path).unwrap();
    // A readable, valid existing installation can fit its frame yet lack room
    // for a new Body binding. The WAL's 2MiB limit cannot authorize that growth.
    installation.body_state = None;
    installation.product_executable.clear();
    let baseline = serde_json::to_vec_pretty(&installation).unwrap().len();
    installation.product_executable = "x".repeat(64 * 1024 - baseline);
    let old = serde_json::to_vec_pretty(&installation).unwrap();
    assert_eq!(old.len(), 64 * 1024);
    fs::write(&path, &old).unwrap();
    read_installation(&path).unwrap();
    let biography_path = root.join("body/biography.json");
    let previous_biography = fs::read(&biography_path).unwrap();
    let error = retain(&root, &biography, None, None).unwrap_err();
    assert_eq!(
        error,
        "installed Host selection exceeds retained installation bound"
    );
    assert_eq!(fs::read(&path).unwrap(), old);
    assert_eq!(fs::read(biography_path).unwrap(), previous_biography);
    assert!(!root.join("body/owner-transaction.json").exists());
    read_installation(&path).unwrap();
    fs::remove_dir_all(root).unwrap();
}
