//! This stage belongs solely to an already journaled release. Normal
//! installation staging is never overwritten, reused or cleared by recovery.
use super::*;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
pub(super) const STAGE: &str = "member-release-selector.tmp";

pub(super) fn select(state: &Path, after: &[u8]) -> Result<(), String> {
    let path = state.join(STAGE);
    let mut options = fs::OpenOptions::new();
    options
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW);
    if exists(&path)? {
        let m = super::super::stop::regular(&path)?;
        if m.uid() != unsafe { libc::geteuid() }
            || m.mode() & 0o077 != 0
            || (m.len() != 0 && !after.starts_with(&bounded_read(&path, LIMIT)?))
        {
            return Err("member selector staging differs from committed release".into());
        }
        options.truncate(true);
    } else {
        options.create_new(true);
    }
    let mut stage = options.open(&path).map_err(|e| e.to_string())?;
    stage
        .write_all(after)
        .and_then(|()| stage.sync_all())
        .map_err(|e| e.to_string())?;
    fs::rename(path, state.join("installation.json")).map_err(|e| e.to_string())?;
    sync(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_or_exact_interrupted_stage_only() {
        let f = membership::producer_fixture();
        let stage = f.root.join(STAGE);
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&stage)
            .unwrap();
        file.write_all(b"wrong").unwrap();
        assert!(select(&f.root, b"new selector").is_err());
        assert_eq!(fs::read(&stage).unwrap(), b"wrong");
        file.set_len(0).unwrap();
        drop(file);
        select(&f.root, b"new selector").unwrap();
        assert_eq!(
            fs::read(f.root.join("installation.json")).unwrap(),
            b"new selector"
        );
    }
}
