//! Caller-funded limb work for offline numerical evidence. Preparation,
//! transport framing and byte storage have separate bounds.
use super::{NearRefusal, NEAR_NUMERICAL_WORK, NEAR_TOTAL_NUMERICAL_WORK};

/// Full allowances are reserved before use. No refund on a short buffer,
/// malformed value or early completion. The individual meters stay unchanged.
#[derive(Debug)]
pub struct NumericalReplayWork {
    remaining: u64,
}
impl NumericalReplayWork {
    // Reserve primitive validation separately from explicit arithmetic.
    // The shared bound covers the full frame and all record-field revisits.
    // Cover independent conversion, certificate arithmetic and midpoint replay.
    pub const PAIR: u64 = 3 * NEAR_NUMERICAL_WORK + conduit_core::MATHEMATICAL_NEAR_VALIDATION_WORK;
    // Reserve the larger of the two sealed producer envelopes.
    pub const REPORT: u64 = if NEAR_TOTAL_NUMERICAL_WORK > super::enclosed::EnclosedProducer::WORK {
        NEAR_TOTAL_NUMERICAL_WORK
    } else {
        super::enclosed::EnclosedProducer::WORK
    };

    pub const fn new(maximum_limb_work: u64) -> Self {
        Self {
            remaining: maximum_limb_work,
        }
    }

    pub const fn remaining(&self) -> u64 {
        self.remaining
    }

    /// u16 counts match the admitted Each limits. Even both maximum counts
    /// together fit in u64 with the installed numerical bounds.
    pub const fn required(pairs: u16, reports: u16) -> u64 {
        pairs as u64 * Self::PAIR + reports as u64 * Self::REPORT
    }

    pub(crate) fn charge(&mut self, amount: u64) -> Result<(), NearRefusal> {
        self.remaining = self
            .remaining
            .checked_sub(amount)
            .ok_or(NearRefusal::Work)?;
        Ok(())
    }
}
