//! Canonical identity for one boot-scoped Play.
use super::{hex_digest, ActivePlayId, BootId, HostId, PlanId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivePlayIdentity {
    pub active_play_id: ActivePlayId,
    pub plan_id: PlanId,
    pub host_id: HostId,
    pub boot_id: BootId,
    pub play_sequence: u64,
}

impl ActivePlayIdentity {
    /// Check the canonical identity without cloning any owned Plan or Host identifiers.
    pub fn has_canonical_id(&self) -> bool {
        let digest = active_play_digest(
            self.plan_id.as_str(),
            self.host_id.as_str(),
            self.boot_id.as_str(),
            self.play_sequence,
        );
        let mut encoded = [0; 64];
        encode_hex(&digest, &mut encoded);
        self.active_play_id.as_str().as_bytes() == encoded
    }
}

pub fn bind_active_play(
    plan_id: &PlanId,
    host_id: &HostId,
    boot_id: &BootId,
    play_sequence: u64,
) -> ActivePlayIdentity {
    let digest = active_play_digest(
        plan_id.as_str(),
        host_id.as_str(),
        boot_id.as_str(),
        play_sequence,
    );
    ActivePlayIdentity {
        active_play_id: ActivePlayId::from(hex_digest(&digest)),
        plan_id: plan_id.clone(),
        host_id: host_id.clone(),
        boot_id: boot_id.clone(),
        play_sequence,
    }
}

/// Allocation-independent canonical digest for a boot-scoped active play.
/// Firmware can format this into fixed storage while hosted callers use
/// [`bind_active_play`] for the owned identity wrapper.
pub fn active_play_digest(
    plan_id: &str,
    host_id: &str,
    boot_id: &str,
    play_sequence: u64,
) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash_identity_string(&mut hash, "active-play");
    hash_identity_string(&mut hash, plan_id);
    hash_identity_string(&mut hash, host_id);
    hash_identity_string(&mut hash, boot_id);
    hash.update(play_sequence.to_le_bytes());
    hash.finalize().into()
}

fn hash_identity_string(hash: &mut Sha256, value: &str) {
    hash.update((value.len() as u32).to_le_bytes());
    hash.update(value.as_bytes());
}

pub(super) fn encode_hex(digest: &[u8], encoded: &mut [u8]) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for (byte, pair) in digest.iter().zip(encoded.as_chunks_mut::<2>().0) {
        pair[0] = DIGITS[usize::from(byte >> 4)];
        pair[1] = DIGITS[usize::from(byte & 15)];
    }
}
