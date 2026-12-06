//! Exact, bounded historical execution records prepared for custody transfer.
use super::*;

const SCHEMA: &str = "conduit.body/execution-custody-archive@1";
const MAX_ARCHIVE_BYTES: u64 = MAX_RECORD_BYTES * MAX_RECEIPTS as u64 + MAX_INDEX_BYTES;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    pub(super) sha256: String,
    pub(super) records: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Segment {
    schema: String,
    host_id: String,
    body_id: String,
    digests: Vec<String>,
    records: Vec<Record>,
}

impl Segment {
    fn verify(&self, host: &str, body: &str) -> Result<(), String> {
        if self.schema != SCHEMA
            || self.host_id != host
            || self.body_id != body
            || self.digests.is_empty()
            || self.digests.len() > MAX_RECEIPTS
            || self.digests.len() != self.records.len()
            || self.digests.iter().collect::<BTreeSet<_>>().len() != self.digests.len()
        {
            return Err("execution archive has invalid scope or capacity".into());
        }
        for (hash, entry) in self.digests.iter().zip(&self.records) {
            if entry.schema != RECORD_SCHEMA
                || entry.host_id != host
                || entry.body_id != body
                || digest(&bytes(entry)?) != *hash
            {
                return Err(
                    "execution archive record differs from its ordered custody digest".into(),
                );
            }
            record(host, body, entry.receipt.clone())?;
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub(super) fn prepare(
    root: &Path,
    index: &Index,
    prefix: usize,
) -> Result<(Receipt, Vec<u8>), String> {
    // Retain at least the latest active receipt. Its ordinary readback must
    // remain available as the index moves to a new live suffix.
    if prefix == 0 || prefix >= index.history.len() {
        return Err(
            "execution archive must transfer a nonempty prefix and retain the latest".into(),
        );
    }
    validate(index, &index.host_id, &index.body_id)?;
    inventory(root, &index.history, false)?;
    verify_history(root, index)?;
    let latest = index
        .last_execution
        .as_ref()
        .ok_or("execution archive has no current receipt to retain")?;
    let latest = record(&index.host_id, &index.body_id, latest.clone())?;
    let latest_digest = digest(&bytes(&latest)?);
    if !index.history[prefix..].contains(&latest_digest) {
        return Err("execution archive would retire the current receipt".into());
    }
    let digests = index.history[..prefix].to_vec();
    let records = digests
        .iter()
        .map(|hash| read_record(root, hash, &index.host_id, &index.body_id))
        .collect::<Result<_, _>>()?;
    let segment = Segment {
        schema: SCHEMA.into(),
        host_id: index.host_id.clone(),
        body_id: index.body_id.clone(),
        digests,
        records,
    };
    segment.verify(&index.host_id, &index.body_id)?;
    let encoded = serde_json::to_vec(&segment).map_err(|error| error.to_string())?;
    if encoded.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err("execution archive exceeds its finite byte bound".into());
    }
    let receipt = Receipt {
        sha256: digest(&encoded),
        records: segment.records.len(),
    };
    Ok((receipt, encoded))
}

fn checked(encoded: &[u8], receipt: &Receipt, host: &str, body: &str) -> Result<Segment, String> {
    if encoded.len() as u64 > MAX_ARCHIVE_BYTES || digest(encoded) != receipt.sha256 {
        return Err("execution archive bytes differ from the selected receipt".into());
    }
    let segment: Segment = serde_json::from_slice(encoded).map_err(|error| error.to_string())?;
    segment.verify(host, body)?;
    if segment.records.len() != receipt.records {
        return Err("execution archive record count differs from the selected receipt".into());
    }
    Ok(segment)
}

pub(super) fn read(
    path: &Path,
    receipt: &Receipt,
    host: &str,
    body: &str,
) -> Result<Vec<String>, String> {
    Ok(read_segment(path, receipt, host, body)?.digests)
}

pub(super) fn visit(
    path: &Path,
    receipt: &Receipt,
    host: &str,
    body: &str,
    visit: &mut impl FnMut(Value) -> Result<(), String>,
) -> Result<(), String> {
    for entry in read_segment(path, receipt, host, body)?.records {
        visit(entry.receipt)?;
    }
    Ok(())
}

fn read_segment(path: &Path, receipt: &Receipt, host: &str, body: &str) -> Result<Segment, String> {
    if !fs::symlink_metadata(path)
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("execution archive is not an ordinary file".into());
    }
    let encoded = bounded_read(path, MAX_ARCHIVE_BYTES)?;
    checked(&encoded, receipt, host, body)
}
