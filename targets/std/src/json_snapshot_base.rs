//! Descriptive Base identity grammar for the finite selected JSON profile.
use conduit_std_offers::JSON_SNAPSHOT_BASE;
/// Only the legacy selected residence or a finite checked manifest Base slot.
pub(crate) fn valid_base_id(value: &str) -> bool {
    value == JSON_SNAPSHOT_BASE
        || (0..16).any(|index| {
            let bytes = value.as_bytes();
            if index < 10 {
                bytes == [b'b', b'a', b's', b'e', b'/', b'0' + index]
            } else {
                bytes == [b'b', b'a', b's', b'e', b'/', b'1', b'0' + index - 10]
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_legacy_or_canonical_finite_manifest_slots_are_descriptive_ids() {
        assert!(valid_base_id(JSON_SNAPSHOT_BASE));
        for value in ["base/0", "base/9", "base/10", "base/15"] {
            assert!(valid_base_id(value));
        }
        for value in [
            "",
            "base/",
            "base/00",
            "base/01",
            "base/16",
            "base/-1",
            "foreign/base/0",
        ] {
            assert!(!valid_base_id(value));
        }
    }
}
