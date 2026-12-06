//! Replayable retirement of a verified prefix after durable archive selection.
use super::*;

const MAX_ARCHIVES: usize = 128;
const MAX_JOURNAL_BYTES: u64 = 1024;
const SCHEMA: &str = "conduit.body/execution-custody-transfer@1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transfer {
    schema: String,
    before: String,
    after: String,
    archive: archive::Receipt,
}

pub(super) fn valid_archive_receipts(receipts: &[archive::Receipt]) -> bool {
    receipts.len() <= MAX_ARCHIVES
        && receipts
            .iter()
            .map(|entry| &entry.sha256)
            .collect::<BTreeSet<_>>()
            .len()
            == receipts.len()
        && receipts.iter().all(|entry| {
            (1..MAX_RECEIPTS).contains(&entry.records)
                && super::super::super::super::valid_digest(&entry.sha256)
        })
}

pub(in super::super) fn journal_path(root: &Path) -> std::path::PathBuf {
    root.join("body/execution-transfer.json")
}

fn archive_path(root: &Path, receipt: &archive::Receipt) -> std::path::PathBuf {
    root.join("body").join(format!(
        "execution-archive-{}.json",
        slot_stem(&receipt.sha256)
    ))
}

pub(super) fn verify_retired(root: &Path, index: &Index) -> Result<(), String> {
    visit_retired(root, index, &mut |_| Ok(()))
}

pub(super) fn visit_retired(
    root: &Path,
    index: &Index,
    visit: &mut impl FnMut(Value) -> Result<(), String>,
) -> Result<(), String> {
    for receipt in &index.archives {
        archive::visit(
            &archive_path(root, receipt),
            receipt,
            &index.host_id,
            &index.body_id,
            visit,
        )?;
    }
    Ok(())
}

fn next_index(
    mut current: Index,
    receipt: &archive::Receipt,
    digests: &[String],
) -> Result<Index, String> {
    if !current.history.starts_with(digests) || current.history.len() <= digests.len() {
        return Err("execution transfer archive differs from the live prefix".into());
    }
    current.history.drain(..digests.len());
    current.archives.push(receipt.clone());
    current.sha256 = checksum(&current)?;
    validate(&current, &current.host_id, &current.body_id)?;
    Ok(current)
}

#[cfg(target_os = "linux")]
pub(in super::super) fn retire_prefix(
    root: &Path,
    host: &str,
    body: &str,
    prefix: usize,
    expected_index: Option<&str>,
) -> Result<Value, String> {
    recover_transfer(root, host, body)?;
    let current = index(root, host, body, false)?;
    let (receipt, encoded) = archive::prepare(root, &current, prefix)?;
    let Some(expected_index) = expected_index else {
        return Ok(serde_json::json!({"index_sha256": current.sha256, "archive": receipt}));
    };
    if current.sha256 != expected_index {
        return Err("execution custody changed since archive preview".into());
    }
    let next = next_index(current.clone(), &receipt, &current.history[..prefix])?;
    verify_history(root, &next)?;
    write_bytes_atomic(&staging_path(root), &encoded)?;
    let journal = Transfer {
        schema: SCHEMA.into(),
        before: current.sha256,
        after: next.sha256,
        archive: receipt.clone(),
    };
    let encoded = serde_json::to_vec(&journal).map_err(|error| error.to_string())?;
    write_bytes_atomic(&journal_path(root), &encoded)?;
    recover_transfer(root, host, body)?;
    serde_json::to_value(receipt).map_err(|error| error.to_string())
}

pub(in super::super) fn recover_transfer(
    root: &Path,
    host: &str,
    body: &str,
) -> Result<(), String> {
    let journal_path = journal_path(root);
    match fs::symlink_metadata(&journal_path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err("execution transfer journal is not an ordinary file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string()),
    }
    let journal: Transfer =
        serde_json::from_slice(&bounded_read(&journal_path, MAX_JOURNAL_BYTES)?)
            .map_err(|error| error.to_string())?;
    if journal.schema != SCHEMA || !valid_archive_receipts(std::slice::from_ref(&journal.archive)) {
        return Err("execution transfer journal has invalid scope or capacity".into());
    }
    let destination = archive_path(root, &journal.archive);
    let digests = match fs::symlink_metadata(&destination) {
        Ok(_) => archive::read(&destination, &journal.archive, host, body)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let staging = staging_path(root);
            let digests = archive::read(&staging, &journal.archive, host, body)?;
            fs::rename(&staging, &destination).map_err(|error| error.to_string())?;
            sync_body_directory(root)?;
            digests
        }
        Err(error) => return Err(error.to_string()),
    };
    let current = index(root, host, body, false)?;
    let selected = if current.sha256 == journal.before {
        inventory(root, &current.history, false)?;
        verify_history(root, &current)?;
        let next = next_index(current, &journal.archive, &digests)?;
        if next.sha256 != journal.after {
            return Err("execution transfer index identity differs".into());
        }
        verify_history(root, &next)?;
        write_index(root, &next)?;
        next
    } else if current.sha256 == journal.after && current.archives.last() == Some(&journal.archive) {
        current
    } else {
        return Err("execution transfer journal differs from the installed index".into());
    };
    verify_history(root, &selected)?;
    let mut allowed = selected.history;
    allowed.extend(digests.iter().cloned());
    inventory(root, &allowed, false)?;
    for hash in digests {
        if allowed[..allowed.len() - journal.archive.records].contains(&hash) {
            return Err("execution transfer overlaps the selected active suffix".into());
        }
        let file = path(root, &hash);
        match fs::symlink_metadata(&file) {
            Ok(_) => {
                read_record(root, &hash, host, body)?;
                fs::remove_file(file).map_err(|error| error.to_string())?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    #[cfg(unix)]
    fs::File::open(root.join("body/execution-custody"))
        .and_then(|directory| directory.sync_all())
        .map_err(|error| error.to_string())?;
    fs::remove_file(&journal_path).map_err(|error| error.to_string())?;
    sync_body_directory(root)
}

fn staging_path(root: &Path) -> std::path::PathBuf {
    root.join("body/execution-archive-staged.json")
}

fn sync_body_directory(_root: &Path) -> Result<(), String> {
    #[cfg(unix)]
    fs::File::open(_root.join("body"))
        .and_then(|directory| directory.sync_all())
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
#[path = "transfer_tests.rs"]
mod tests;
