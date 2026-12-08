//! Bounded digests shared by the supervisor and native worker.
use super::NativeBackingRefusal;
use sha2::{Digest, Sha256};
use std::io::Read;

pub(super) fn file_digest(path: &std::path::Path) -> Result<[u8; 32], NativeBackingRefusal> {
    let mut file = std::fs::File::open(path).map_err(|_| NativeBackingRefusal::Io)?;
    digest_file(&mut file)
}
pub(super) fn digest_file(file: &mut std::fs::File) -> Result<[u8; 32], NativeBackingRefusal> {
    let mut digest = Sha256::new();
    let mut buf = [0u8; 8192];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|_| NativeBackingRefusal::Io)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > 128 * 1024 * 1024 {
            return Err(NativeBackingRefusal::UnsupportedProfile);
        }
        digest.update(&buf[..n]);
    }
    Ok(digest.finalize().into())
}
