//! Token projection for the exact Ryan voice configuration.

use super::NativeBackingRefusal as Refusal;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const CONFIG_SHA256: [u8; 32] = [
    68, 3, 76, 5, 108, 177, 86, 129, 178, 173, 73, 67, 7, 199, 243, 242, 228, 73, 157, 18, 83, 199,
    0, 199, 17, 250, 10, 70, 7, 255, 231, 141,
];
pub(super) const TOKEN_LIMIT: usize = 256;
const MAX_CONFIG_BYTES: usize = 16 * 1024;
// One-byte token IDs in the reviewed Ryan configuration.
const MAX_PHONEMES: usize = 256;

#[derive(Deserialize)]
struct VoiceConfig {
    phoneme_id_map: BTreeMap<char, [u8; 1]>,
}

/// Admits only the checkpoint's pinned companion configuration. The caller
/// supplies one normalized phoneme sequence from the selected front end.
#[derive(Clone)]
pub struct RyanSpeechTokens {
    phones: [char; MAX_PHONEMES],
    ids: [u8; MAX_PHONEMES],
    count: usize,
}

impl RyanSpeechTokens {
    pub fn prepare(config: &[u8]) -> Result<Self, Refusal> {
        if config.len() > MAX_CONFIG_BYTES {
            return Err(Refusal::Capacity);
        }
        if Sha256::digest(config).as_slice() != CONFIG_SHA256 {
            return Err(Refusal::IdentityMismatch);
        }
        let config: VoiceConfig =
            serde_json::from_slice(config).map_err(|_| Refusal::InvalidInput)?;
        if config.phoneme_id_map.get(&'^') != Some(&[1])
            || config.phoneme_id_map.get(&'_') != Some(&[0])
            || config.phoneme_id_map.get(&'$') != Some(&[2])
        {
            return Err(Refusal::InvalidInput);
        }
        Self::from_ids(config.phoneme_id_map)
    }

    fn from_ids(ids: BTreeMap<char, [u8; 1]>) -> Result<Self, Refusal> {
        if ids.len() > MAX_PHONEMES {
            return Err(Refusal::Capacity);
        }
        let mut tokens = Self {
            phones: ['\0'; MAX_PHONEMES],
            ids: [0; MAX_PHONEMES],
            count: ids.len(),
        };
        for (index, (phone, [id])) in ids.into_iter().enumerate() {
            tokens.phones[index] = phone;
            tokens.ids[index] = id;
        }
        Ok(tokens)
    }

    fn token_id(&self, phone: char) -> Option<u8> {
        self.phones[..self.count]
            .binary_search(&phone)
            .ok()
            .map(|index| self.ids[index])
    }

    /// Writes one complete token sequence including the boundary and padding
    /// tokens. Refusals leave the output untouched.
    pub fn encode(&self, phonemes: &str, output: &mut [i64]) -> Result<usize, Refusal> {
        let limit = output.len().min(TOKEN_LIMIT);
        let mut length = 3;
        for phone in phonemes.chars() {
            if matches!(phone, '^' | '_' | '$') || self.token_id(phone).is_none() {
                return Err(Refusal::InvalidInput);
            }
            length += 2;
            if length > limit {
                return Err(Refusal::Capacity);
            }
        }
        if length == 3 {
            return Err(Refusal::InvalidInput);
        }
        output[..2].copy_from_slice(&[1, 0]);
        for (phone, pair) in phonemes
            .chars()
            .zip(output[2..length - 1].chunks_exact_mut(2))
        {
            let id = self.token_id(phone).expect("validated Ryan phoneme");
            pair.copy_from_slice(&[i64::from(id), 0]);
        }
        output[length - 1] = 2;
        Ok(length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuation_and_stress_keep_order_and_capacity_is_atomic() {
        let encoder =
            RyanSpeechTokens::from_ids(BTreeMap::from([('ˈ', [120]), ('i', [21]), ('.', [10])]))
                .unwrap();
        let mut output = [-1; 9];
        assert_eq!(encoder.encode("ˈi.", &mut output).unwrap(), 9);
        assert_eq!(output, [1, 0, 120, 0, 21, 0, 10, 0, 2]);
        assert_eq!(encoder.encode("ˈi..", &mut output), Err(Refusal::Capacity));
        assert_eq!(
            encoder.encode("i$", &mut output),
            Err(Refusal::InvalidInput)
        );
        assert_eq!(output, [1, 0, 120, 0, 21, 0, 10, 0, 2]);
        assert!(matches!(
            RyanSpeechTokens::prepare(b"{}"),
            Err(Refusal::IdentityMismatch)
        ));
    }
}
