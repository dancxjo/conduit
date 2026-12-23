//! Correlate branches of one admitted finite microphone capture without
//! retaining PCM. The owner supplies the producer's admitted Play and
//! placement, never a recognition or inference worker's local identity.
use super::{PreparedRecognitionWindow, RecognitionInterval, WindowRefusal};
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

/// A projection keeps the full producer key, not just its short clock.
/// Offsets and lengths are in the target grid of RecognitionWindow::PROFILE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QualifiedRecognitionWindow {
    source: QualifiedRecognitionInterval,
    offset: u32,
    frames: u32,
}

impl QualifiedRecognitionWindow {
    pub fn source(self) -> QualifiedRecognitionInterval {
        self.source
    }
    pub fn offset(self) -> u32 {
        self.offset
    }
    pub fn frames(self) -> u32 {
        self.frames
    }
}

impl QualifiedRecognitionInterval {
    /// Project the exact clip belonging to this producer before either branch
    /// returns. A different encoding or interval cannot inherit the binding.
    pub fn project(
        self,
        converter: &PreparedRecognitionWindow,
        encoded: &[u8],
        offset: u32,
        output: &mut [u8],
    ) -> Result<QualifiedRecognitionWindow, WindowRefusal> {
        let window = converter.project(self.interval, encoded, offset, output)?;
        Ok(QualifiedRecognitionWindow {
            source: self,
            offset: window.offset(),
            frames: window.frames(),
        })
    }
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
