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
