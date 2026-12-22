//! Synchronized std residence for one exact Body-lived State binding.
//!
//! A candidate is written and synchronized under a separate name. Only a
//! synchronized rename followed by directory synchronization publishes it as
//! current. Recovery never consults the candidate path, so an interrupted
//! write cannot acquire committed-generation truth.

use super::{
    digest, DurableStateBinding, DurableStateRefusal, RecoveryDisposition, RECOVERY_HEADER_BYTES,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAGIC: &[u8; 8] = b"CDSTATE1";
const HEADER_BYTES: usize = MAGIC.len() + 32 + 8 + 4 + 32;

/// One host-selected residence. Its filesystem location is realization truth;
/// it never enters authored Plot meaning or the portable State identity.
pub struct FileDurableStateResidence {
    binding: DurableStateBinding,
    directory: PathBuf,
}

// Serialize cooperating Linux writers on the binding directory. The Current
// inode is replaced by rename and the candidate must not be opened until
// after admission. Readers still see either complete generation.
#[cfg(target_os = "linux")]
struct Publication(File);

#[cfg(target_os = "linux")]
impl Publication {
    fn acquire(directory: File) -> Result<Self, DurableStateRefusal> {
        directory.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => DurableStateRefusal::PublicationBusy,
            std::fs::TryLockError::Error(_) => DurableStateRefusal::Lost,
        })?;
        Ok(Self(directory))
    }
}

#[cfg(target_os = "linux")]
impl Drop for Publication {
    fn drop(&mut self) {
        // Release even when a fork temporarily shares this file description.
        let _ = self.0.unlock();
    }
}

mod installed;
pub(crate) use installed::InstalledDurableStateHost;

impl FileDurableStateResidence {
    pub fn open(
        root: impl AsRef<Path>,
        binding: DurableStateBinding,
    ) -> Result<Self, DurableStateRefusal> {
        Self::open_prepared(root, binding, super::MAXIMUM_DURABLE_STATE_BYTES)
    }

    /// Application-selected finite envelope admitted before a Play. Ordinary
    /// state/value durable offers retain their independent 4 KiB profile.
    pub(crate) fn open_prepared(
        root: impl AsRef<Path>,
        binding: DurableStateBinding,
        maximum: u32,
    ) -> Result<Self, DurableStateRefusal> {
        binding.validate_prepared(maximum)?;
        let key = binding_key(&binding);
        let directory = root.as_ref().join(hex(&key));
        fs::create_dir_all(&directory).map_err(|_| DurableStateRefusal::Lost)?;
        Ok(Self { binding, directory })
    }

    #[cfg(target_os = "linux")]
    fn publication(&self) -> Result<Publication, DurableStateRefusal> {
        Publication::acquire(File::open(&self.directory).map_err(|_| DurableStateRefusal::Lost)?)
    }

    pub fn binding(&self) -> &DurableStateBinding {
        &self.binding
    }

    pub fn recover(&self) -> Result<(RecoveryDisposition, Vec<u8>), DurableStateRefusal> {
        let path = self.current_path();
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((RecoveryDisposition::Absent, vec![1, 0]));
            }
            Err(_) => return Err(DurableStateRefusal::Lost),
        };
        let maximum = HEADER_BYTES
            .checked_add(self.binding.maximum_value_bytes as usize)
            .ok_or(DurableStateRefusal::Corrupt)?;
        let mut encoded = Vec::new();
        file.take((maximum + 1) as u64)
            .read_to_end(&mut encoded)
            .map_err(|_| DurableStateRefusal::Lost)?;
        if encoded.len() > maximum {
            return Err(DurableStateRefusal::Corrupt);
        }
        let (generation, value) = decode_generation(&self.binding, &encoded)?;
        let mut response = Vec::with_capacity(42 + value.len());
        response.extend_from_slice(&[1, 1]);
        response.extend_from_slice(&generation.to_be_bytes());
        response.extend_from_slice(&digest(value));
        response.extend_from_slice(value);
        Ok((RecoveryDisposition::Recovered { generation }, response))
    }

    /// Recover the committed value with the same validated generation and digest.
    pub fn recover_value(
        &self,
    ) -> Result<(RecoveryDisposition, Option<Vec<u8>>), DurableStateRefusal> {
        let (disposition, mut encoded) = self.recover()?;
        let value = match disposition {
            RecoveryDisposition::Absent => None,
            RecoveryDisposition::Recovered { .. } => Some(encoded.split_off(RECOVERY_HEADER_BYTES)),
        };
        Ok((disposition, value))
    }

    /// Synchronize and publish one exact next generation.
    pub fn commit(&self, generation: u64, value: &[u8]) -> Result<[u8; 41], DurableStateRefusal> {
        if value.len() > self.binding.maximum_value_bytes as usize {
            return Err(DurableStateRefusal::ValueTooLarge);
        }
        #[cfg(target_os = "linux")]
        let _publication = self.publication()?;
        let value_digest = digest(value);
        if !requires_publication(self.read_current_generation()?, generation, value_digest)? {
            return Ok(receipt(generation, value_digest));
        }
        self.write_candidate(generation, value)?;
        fs::rename(self.candidate_path(), self.current_path())
            .map_err(|_| DurableStateRefusal::Lost)?;
        File::open(&self.directory)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| DurableStateRefusal::Lost)?;
        Ok(receipt(generation, value_digest))
    }

    /// Publish a verified import into an empty residence without replacing a
    /// checkpoint that another opener has already published.
    pub(crate) fn import_generation(
        &self,
        generation: u64,
        value: &[u8],
    ) -> Result<(), DurableStateRefusal> {
        use std::sync::atomic::{AtomicU64, Ordering};

        #[cfg(target_os = "linux")]
        let _publication = self.publication()?;
        static NEXT_IMPORT: AtomicU64 = AtomicU64::new(0);
        let encoded = encode_generation(&self.binding, generation, value)?;
        let (path, mut file) = loop {
            let serial = NEXT_IMPORT.fetch_add(1, Ordering::Relaxed);
            let path = self
                .directory
                .join(format!("import-{}-{serial}", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => break (path, file),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(DurableStateRefusal::Lost),
            }
        };
        let result = (|| {
            file.write_all(&encoded)
                .and_then(|()| file.sync_all())
                .map_err(|_| DurableStateRefusal::Lost)?;
            match fs::hard_link(&path, self.current_path()) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    match self.read_current_generation()? {
                        Some((current, hash))
                            if current > generation
                                || (current == generation && hash == digest(value)) => {}
                        _ => return Err(DurableStateRefusal::ConflictingDigest),
                    }
                }
                Err(_) => return Err(DurableStateRefusal::Lost),
            }
            File::open(&self.directory)
                .and_then(|directory| directory.sync_all())
                .map_err(|_| DurableStateRefusal::Lost)
        })();
        drop(file);
        let _ = fs::remove_file(path);
        result
    }

    fn write_candidate(&self, generation: u64, value: &[u8]) -> Result<(), DurableStateRefusal> {
        let encoded = encode_generation(&self.binding, generation, value)?;
        let mut candidate = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(self.candidate_path())
            .map_err(|_| DurableStateRefusal::Lost)?;
        candidate
            .write_all(&encoded)
            .and_then(|()| candidate.sync_all())
            .map_err(|_| DurableStateRefusal::Lost)
    }

    fn read_current_generation(&self) -> Result<Option<(u64, [u8; 32])>, DurableStateRefusal> {
        let mut encoded = Vec::new();
        match File::open(self.current_path()) {
            Ok(mut file) => {
                file.read_to_end(&mut encoded)
                    .map_err(|_| DurableStateRefusal::Lost)?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(DurableStateRefusal::Lost),
        }
        let (generation, value) = decode_generation(&self.binding, &encoded)?;
        Ok(Some((generation, digest(value))))
    }

    fn current_path(&self) -> PathBuf {
        self.directory.join("current")
    }

    fn candidate_path(&self) -> PathBuf {
        self.directory.join("candidate")
    }

    #[cfg(test)]
    fn synchronize_candidate_without_publication(
        &self,
        generation: u64,
        value: &[u8],
    ) -> Result<(), DurableStateRefusal> {
        self.write_candidate(generation, value)
    }
}

fn binding_key(binding: &DurableStateBinding) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for value in [
        binding.body.as_bytes(),
        binding.state.as_str().as_bytes(),
        binding.value_kind.as_str().as_bytes(),
    ] {
        hasher.update((value.len() as u64).to_be_bytes());
        hasher.update(value);
    }
    hasher.update(binding.maximum_value_bytes.to_be_bytes());
    hasher.finalize().into()
}

fn encode_generation(
    binding: &DurableStateBinding,
    generation: u64,
    value: &[u8],
) -> Result<Vec<u8>, DurableStateRefusal> {
    if generation == 0 || value.len() > binding.maximum_value_bytes as usize {
        return Err(DurableStateRefusal::ValueTooLarge);
    }
    let mut encoded = vec![0; HEADER_BYTES + value.len()];
    encode_generation_into(binding, generation, value, &mut encoded)?;
    Ok(encoded)
}

fn encode_generation_into(
    binding: &DurableStateBinding,
    generation: u64,
    value: &[u8],
    encoded: &mut [u8],
) -> Result<usize, DurableStateRefusal> {
    if generation == 0 || value.len() > binding.maximum_value_bytes as usize {
        return Err(DurableStateRefusal::ValueTooLarge);
    }
    let length = HEADER_BYTES + value.len();
    let encoded = encoded
        .get_mut(..length)
        .ok_or(DurableStateRefusal::ValueTooLarge)?;
    encoded[..8].copy_from_slice(MAGIC);
    encoded[8..40].copy_from_slice(&binding_key(binding));
    encoded[40..48].copy_from_slice(&generation.to_be_bytes());
    encoded[48..52].copy_from_slice(&(value.len() as u32).to_be_bytes());
    encoded[52..84].copy_from_slice(&digest(value));
    encoded[84..].copy_from_slice(value);
    Ok(length)
}

fn decode_generation<'a>(
    binding: &DurableStateBinding,
    encoded: &'a [u8],
) -> Result<(u64, &'a [u8]), DurableStateRefusal> {
    if encoded.len() < HEADER_BYTES || &encoded[..MAGIC.len()] != MAGIC {
        return Err(DurableStateRefusal::Corrupt);
    }
    if encoded[MAGIC.len()..MAGIC.len() + 32] != binding_key(binding) {
        return Err(DurableStateRefusal::Incompatible);
    }
    let mut cursor = MAGIC.len() + 32;
    let generation = u64::from_be_bytes(
        encoded[cursor..cursor + 8]
            .try_into()
            .map_err(|_| DurableStateRefusal::Corrupt)?,
    );
    cursor += 8;
    let value_len = u32::from_be_bytes(
        encoded[cursor..cursor + 4]
            .try_into()
            .map_err(|_| DurableStateRefusal::Corrupt)?,
    ) as usize;
    cursor += 4;
    let expected: [u8; 32] = encoded[cursor..cursor + 32]
        .try_into()
        .map_err(|_| DurableStateRefusal::Corrupt)?;
    cursor += 32;
    if generation == 0
        || value_len > binding.maximum_value_bytes as usize
        || encoded.len() != cursor + value_len
        || digest(&encoded[cursor..]) != expected
    {
        return Err(DurableStateRefusal::Corrupt);
    }
    Ok((generation, &encoded[cursor..]))
}

fn requires_publication(
    existing: Option<(u64, [u8; 32])>,
    generation: u64,
    value_digest: [u8; 32],
) -> Result<bool, DurableStateRefusal> {
    match existing {
        Some((current, previous)) if current == generation => {
            if previous == value_digest {
                Ok(false)
            } else {
                Err(DurableStateRefusal::ConflictingDigest)
            }
        }
        Some((current, _)) if current.checked_add(1) != Some(generation) => {
            Err(DurableStateRefusal::GenerationGap)
        }
        None if generation != 1 => Err(DurableStateRefusal::GenerationGap),
        _ => Ok(true),
    }
}

fn receipt(generation: u64, digest: [u8; 32]) -> [u8; 41] {
    let mut receipt = [0; 41];
    receipt[0] = 1;
    receipt[1..9].copy_from_slice(&generation.to_be_bytes());
    receipt[9..].copy_from_slice(&digest);
    receipt
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(DIGITS[usize::from(byte >> 4)] as char);
        output.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    output
}

#[cfg(test)]
#[path = "residence_tests.rs"]
mod tests;
