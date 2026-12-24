//! Bounded exact mathematical integers and rationals. This is denotation, not a
//! choice of machine realization. Multi-limb arithmetic spends explicit work;
//! no operation allocates, rounds or changes existing Scalar/Quantity semantics.
mod angle_reference;
mod cyclic_frequency;
pub use cyclic_frequency::*;
mod inverse_angle_writer;
pub use inverse_angle_writer::*;
mod mathematical_angle;
pub use mathematical_angle::*;
mod binary32;
mod binary64;
mod enclosed_binary64;
mod enclosure;
mod natural;
mod projection;
mod quantity;
mod rational;
mod realization;
mod root;
mod symbolic;
mod trigonometry;
pub use angle_reference::*;
pub use binary32::*;
pub use binary64::*;
pub use enclosed_binary64::*;
pub use enclosure::*;
pub use projection::*;
pub use quantity::*;
pub use rational::*;
pub use realization::*;
pub use root::*;
pub use symbolic::*;
pub use trigonometry::*;

pub const EXACT_NUMERIC_MAX_BITS: usize = 4096;
pub const EXACT_NUMERIC_MAX_DECIMAL_BYTES: usize = 1236;
pub const EXACT_RATIONAL_MAX_ENCODED_BYTES: usize = 6 + 2 * EXACT_NUMERIC_MAX_BITS / 8;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ExactNumericRefusal {
    InvalidLiteral,
    ExtentExceeded,
    WorkLimit,
    DivisionByZero,
    NonCanonicalEncoding,
    UnsupportedVersion,
    OutOfRange,
    InexactProjection,
    EncodingBufferTooSmall,
}

/// Counts conservative limb work, independently of empirical time measurements.
/// Exhaustion is a refusal; callers admit this budget before numerical work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExactNumericWork {
    remaining: u64,
    spent: u64,
}
impl ExactNumericWork {
    pub const fn new(maximum_limb_work: u64) -> Self {
        Self {
            remaining: maximum_limb_work,
            spent: 0,
        }
    }
    pub const fn spent(self) -> u64 {
        self.spent
    }
    pub const fn remaining(self) -> u64 {
        self.remaining
    }
    /// Run a bounded sub-operation and charge its actual work, including refusal.
    /// The child cannot receive more work than this caller still owns.
    pub fn with_limit<T, E>(
        &mut self,
        maximum_limb_work: u64,
        operation: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<ExactNumericRefusal>,
    {
        let mut local = Self::new(self.remaining.min(maximum_limb_work));
        let result = operation(&mut local);
        self.charge(local.spent).map_err(E::from)?;
        result
    }

    fn charge(&mut self, amount: u64) -> Result<(), ExactNumericRefusal> {
        if amount > self.remaining {
            return Err(ExactNumericRefusal::WorkLimit);
        }
        self.remaining -= amount;
        self.spent += amount;
        Ok(())
    }
}
