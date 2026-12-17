//! Exact startup advertisement commitment, streamed without a second owned catalog.
use conduit_core::HostAdvertisement;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Write};

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StartupOfferCommitment {
    pub(crate) bytes: u64,
    pub(crate) sha256: [u8; 32],
}

impl StartupOfferCommitment {
    pub(crate) fn observe(advertisement: &HostAdvertisement) -> Result<Self, String> {
        let mut output = DigestWriter::default();
        serde_json::to_writer(&mut output, advertisement)
            .map_err(|error| format!("commit exact startup Host advertisement: {error}"))?;
        Ok(Self {
            bytes: output.bytes,
            sha256: output.digest.finalize().into(),
        })
    }

    pub(crate) fn requires_compact_startup(&self) -> bool {
        // Leave space for the ordinary Host envelope around the advertisement.
        self.bytes
            > (conduit_std_host::body_execution::STARTUP_MEMBER_CONTROL_FRAME_BYTES - 4096) as u64
    }
}

#[derive(Default)]
struct DigestWriter {
    bytes: u64,
    digest: Sha256,
}

impl Write for DigestWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| io::Error::other("startup advertisement byte count overflow"))?;
        self.digest.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_startup_commitment_covers_the_complete_canonical_offer() {
        let mut advertisement = conduit_std_host::StdHost::new().advertisement().clone();
        let canonical = serde_json::to_vec(&advertisement).unwrap();
        let actual = StartupOfferCommitment::observe(&advertisement).unwrap();
        assert_eq!(actual.bytes, canonical.len() as u64);
        assert_eq!(actual.sha256, <[u8; 32]>::from(Sha256::digest(&canonical)));
        assert!(actual.requires_compact_startup());
        advertisement.offer_generation.0 += 1;
        assert_ne!(
            actual,
            StartupOfferCommitment::observe(&advertisement).unwrap()
        );
    }
}
