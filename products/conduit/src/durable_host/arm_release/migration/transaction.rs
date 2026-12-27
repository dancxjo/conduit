//! The selector is the commit point. Never downgrade a committed selector,
//! including after a lost acknowledgement. One fence, shared with startup.
use super::*;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;

const SCHEMA: &str = "conduit.install/arm64-member-transition@1";
const MAX: u64 = 64 * 1024;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Pair {
    pub(super) selector: Vec<u8>,
    pub(super) unit: Vec<u8>,
}

// Deliberately incompatible with ordinary Pending. Neither recovery command
// can interpret the other one's marker as a first installation.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fence {
    schema: String,
    review_sha256: String,
    legacy: Pair,
}

impl Pair {
    fn read(state: &Path) -> Result<Self, String> {
        let read = |name: &str| {
            let path = state.join(name);
            regular(&path)?;
            bounded_read(&path, MAX)
        };
        Ok(Self {
            selector: read(SELECTOR)?,
            unit: read(UNIT)?,
        })
    }

    pub(super) fn predecessor(options: &MemberMigration) -> Result<Self, String> {
        let state = &options.state_dir;
        if !options.recover_interrupted {
            require_no_pending(state)?;
            return Self::read(state);
        }
        let marker = state.join(MARKER);
        private(&marker, false)?;
        let fence: Fence = serde_json::from_slice(&bounded_read(&marker, 1024 * 1024)?)
            .map_err(|_| "not a recoverable ARM64 member migration")?;
        if fence.schema != SCHEMA
            || fence.review_sha256 != options.review_sha256
            || fence.legacy.selector.len() as u64 > MAX
            || fence.legacy.unit.len() as u64 > MAX
        {
            return Err("interrupted migration requires original independent review".into());
        }
        Ok(fence.legacy)
    }

    pub(super) fn destination(state: &Path, next: &Installation) -> Result<Self, String> {
        let selector = serde_json::to_vec_pretty(next).map_err(|e| e.to_string())?;
        let unit = linux_service_definition(state, next)?.into_bytes();
        if selector.len() as u64 > MAX || unit.len() as u64 > MAX {
            return Err("migration exceeds durable selector or service bound".into());
        }
        Ok(Self { selector, unit })
    }
}

// Use fresh private staging so a torn write cannot block explicit recovery.
// No service manager files outside the existing installation are touched.
fn write(state: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let tmp = state.join(fresh_identity(".arm-migration", name).replace('/', "-"));
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    out.write_all(bytes)
        .and_then(|()| out.sync_all())
        .and_then(|()| fs::rename(&tmp, state.join(name)))
        .map_err(|e| {
            format!("ARM64 migration write failed; inspect fence before proceeding: {e}")
        })?;
    sync_directory(state)
}

fn fence(options: &MemberMigration, before: Pair) -> Result<(), String> {
    let bytes = serde_json::to_vec(&Fence {
        schema: SCHEMA.into(),
        review_sha256: options.review_sha256.clone(),
        legacy: before,
    })
    .map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err("migration fence too large".into());
    }
    absent(&options.state_dir.join(MARKER))?;
    write(&options.state_dir, MARKER, &bytes)
}

pub(super) fn select(options: &MemberMigration, before: Pair, after: Pair) -> Result<(), String> {
    let state = &options.state_dir;
    let current = Pair::read(state)?;
    let (selected, disposition) = if options.recover_interrupted {
        if current == after {
            (after, "reviewed selector already committed")
        } else if current.selector == before.selector
            && (current.unit == before.unit || current.unit == after.unit)
        {
            if current.unit != before.unit {
                write(state, UNIT, &before.unit)?;
            }
            (
                before,
                "interrupted before commit; original legacy selector retained without reviewed ABI",
            )
        } else {
            return Err("unrecognized interrupted selector/unit pair; keep fenced".into());
        }
    } else {
        if current != before {
            return Err("stopped legacy selection changed before commit".into());
        }
        fence(options, before)?;
        write(state, UNIT, &after.unit)?;
        write(state, SELECTOR, &after.selector)?;
        (after, "reviewed selector committed")
    };
    if Pair::read(state)? != selected {
        return Err("migration outcome uncertain; keep fenced".into());
    }
    sync_directory(state)?;
    clear(state).map_err(|_| {
        "migration acknowledgement unknown; inspect selector and fence before any action"
    })?;
    println!("{disposition}; keep stopped. No membership change, Return or activation performed.");
    Ok(())
}

#[cfg(test)]
#[path = "transaction_tests.rs"]
mod tests;
