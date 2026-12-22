//! Correlate branches of one admitted finite microphone capture without
//! retaining PCM. The owner supplies the producer's admitted Play and
//! placement, never a recognition or inference worker's local identity.
use super::RecognitionInterval;
use conduit_core::{ActivePlayIdentity, PlacementId};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FiniteCaptureSource([u8; 32]);

/// Keep the complete producer identity alongside the frame and content
/// evidence. The short PCM clock is a consistency check, not authority.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct QualifiedRecognitionInterval {
    source: FiniteCaptureSource,
    interval: RecognitionInterval,
}

impl FiniteCaptureSource {
    /// Derive once at capture preparation. The caller must check membership
    /// of the placement in the selected fragment before using this key.
    pub fn bind(play: &ActivePlayIdentity, placement: &PlacementId) -> Option<Self> {
        if play.host_id.as_str().is_empty()
            || play.boot_id.as_str().is_empty()
            || play.plan_id.as_str().is_empty()
            || placement.as_str().is_empty()
            || !play.has_canonical_id()
        {
            return None;
        }
        let mut clock = Sha256::new();
        clock.update(b"conduit/finite-microphone-clock@1\0");
        for identity in [play.active_play_id.as_str(), placement.as_str()] {
            clock.update((identity.len() as u64).to_le_bytes());
            clock.update(identity.as_bytes());
        }
        Some(Self(clock.finalize().into()))
    }

    pub fn clock(self) -> u64 {
        u64::from_le_bytes(self.0[..8].try_into().expect("eight clock bytes")).max(1)
    }

    /// Attach at the branch point, before either asynchronous result returns.
    /// A missing qualification must never match another missing qualification.
    pub fn qualify(self, interval: RecognitionInterval) -> Option<QualifiedRecognitionInterval> {
        (interval.capture_clock() == self.clock()).then_some(QualifiedRecognitionInterval {
            source: self,
            interval,
        })
    }
}

impl std::fmt::Debug for QualifiedRecognitionInterval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("QualifiedRecognitionInterval(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::bind_active_play;
    #[test]
    fn producer_identity_includes_boot_play_and_placement() {
        let play = |boot: &str, sequence| {
            bind_active_play(&"plan".into(), &"host".into(), &boot.into(), sequence)
        };
        let placement = PlacementId::from("microphone");
        let first = play("boot", 0);
        let key = FiniteCaptureSource::bind(&first, &placement).unwrap();
        assert_eq!(key.clock(), 17926102667413087616);
        for next in [play("boot", 1), play("next", 0)] {
            assert!(FiniteCaptureSource::bind(&next, &placement).unwrap() != key);
        }
        assert!(FiniteCaptureSource::bind(&first, &"other".into()).unwrap() != key);
        assert!(FiniteCaptureSource::bind(&first, &"".into()).is_none());
        let mut stale = first;
        stale.boot_id = "replaced".into();
        assert!(FiniteCaptureSource::bind(&stale, &placement).is_none());
    }
}
