//! Portable value contracts carried by typed Ports and Cords.
//!
//! These types describe information only. They do not create Gears, runtime
//! state, implementations, placements, or scheduler identities.

use core::convert::TryFrom;
use sha2::{Digest, Sha256};

use crate::QuantityConversionRefusal;
use crate::{kind_id, KindId};

pub const BOOL_INFO_ID: &str = "value/bool";
pub const BOOL_ENCODED_LEN: usize = 1;
pub const SCALAR_INFO_ID: &str = "value/scalar";
pub const SCALAR_ENCODED_LEN: usize = 8;

const SEMANTIC_DIGEST_DOMAIN: &[u8] = b"conduit.info.semantic.v1";

/// The ordinary Info kind carried by a canonical `&T` data reference.
///
/// This constructs type identity only. Publication, residence, access, and
/// loading remain semantic and realization concerns outside core.
pub fn data_reference_kind(content_kind: &KindId) -> KindId {
    kind_id(&alloc::format!(
        "data/generation-reference<{}>",
        content_kind.as_str()
    ))
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum InfoDecodeError {
    WrongLength {
        expected: usize,
        actual: usize,
    },
    NonCanonicalBoolean(u8),
    NonCanonicalEnum(u8),
    InconsistentValue(&'static str),
    ReservedValue {
        field: &'static str,
        actual: u8,
    },
    OutOfRange {
        field: &'static str,
        minimum: i64,
        maximum: i64,
        actual: i64,
    },
    QuantityConversion(QuantityConversionRefusal),
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ScalarArithmeticError {
    Overflow,
    DivisionByZero,
}

/// The exact two-state value carried by `value/bool`.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InfoBool(bool);

impl InfoBool {
    pub const FALSE: Self = Self(false);
    pub const TRUE: Self = Self(true);

    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }

    /// Encodes false as `00` and true as `01`.
    pub const fn encode(self) -> [u8; BOOL_ENCODED_LEN] {
        [self.0 as u8]
    }

    pub fn decode(encoded: &[u8]) -> Result<Self, InfoDecodeError> {
        if encoded.len() != BOOL_ENCODED_LEN {
            return Err(InfoDecodeError::WrongLength {
                expected: BOOL_ENCODED_LEN,
                actual: encoded.len(),
            });
        }
        match encoded[0] {
            0 => Ok(Self::FALSE),
            1 => Ok(Self::TRUE),
            other => Err(InfoDecodeError::NonCanonicalBoolean(other)),
        }
    }

    pub fn semantic_digest(self) -> [u8; 32] {
        semantic_digest(BOOL_INFO_ID, &self.encode())
    }
}

/// A signed fixed-point scalar with exactly six decimal places.
///
/// The stored `i64` is a count of millionths. Every state is finite, semantic
/// comparison is signed integer ordering, and the canonical encoding is the
/// raw count as eight little-endian two's-complement bytes. Arithmetic never
/// wraps: addition, subtraction, and multiplication return `Overflow` when the
/// exact scaled result cannot fit. Multiplication truncates toward zero when
/// the mathematical result is between representable micro-units.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Scalar(i64);

impl Scalar {
    pub const SCALE: i64 = 1_000_000;
    pub const MIN: Self = Self(i64::MIN);
    pub const MAX: Self = Self(i64::MAX);
    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(Self::SCALE);

    pub const fn from_raw_microunits(raw: i64) -> Self {
        Self(raw)
    }

    pub const fn raw_microunits(self) -> i64 {
        self.0
    }

    pub const fn encode(self) -> [u8; SCALAR_ENCODED_LEN] {
        self.0.to_le_bytes()
    }

    pub fn decode(encoded: &[u8]) -> Result<Self, InfoDecodeError> {
        let bytes: [u8; SCALAR_ENCODED_LEN] =
            encoded
                .try_into()
                .map_err(|_| InfoDecodeError::WrongLength {
                    expected: SCALAR_ENCODED_LEN,
                    actual: encoded.len(),
                })?;
        Ok(Self(i64::from_le_bytes(bytes)))
    }

    pub const fn checked_add(self, rhs: Self) -> Result<Self, ScalarArithmeticError> {
        match self.0.checked_add(rhs.0) {
            Some(value) => Ok(Self(value)),
            None => Err(ScalarArithmeticError::Overflow),
        }
    }

    pub const fn checked_sub(self, rhs: Self) -> Result<Self, ScalarArithmeticError> {
        match self.0.checked_sub(rhs.0) {
            Some(value) => Ok(Self(value)),
            None => Err(ScalarArithmeticError::Overflow),
        }
    }

    pub fn checked_mul(self, rhs: Self) -> Result<Self, ScalarArithmeticError> {
        let scaled = (i128::from(self.0) * i128::from(rhs.0)) / i128::from(Self::SCALE);
        i64::try_from(scaled)
            .map(Self)
            .map_err(|_| ScalarArithmeticError::Overflow)
    }

    pub fn checked_div(self, rhs: Self) -> Result<Self, ScalarArithmeticError> {
        if rhs.0 == 0 {
            return Err(ScalarArithmeticError::DivisionByZero);
        }
        let scaled = i128::from(self.0) * i128::from(Self::SCALE) / i128::from(rhs.0);
        i64::try_from(scaled)
            .map(Self)
            .map_err(|_| ScalarArithmeticError::Overflow)
    }

    pub const fn checked_rem(self, rhs: Self) -> Result<Self, ScalarArithmeticError> {
        if rhs.0 == 0 {
            return Err(ScalarArithmeticError::DivisionByZero);
        }
        match self.0.checked_rem(rhs.0) {
            Some(value) => Ok(Self(value)),
            None => Err(ScalarArithmeticError::Overflow),
        }
    }

    pub const fn checked_neg(self) -> Result<Self, ScalarArithmeticError> {
        match self.0.checked_neg() {
            Some(value) => Ok(Self(value)),
            None => Err(ScalarArithmeticError::Overflow),
        }
    }

    pub fn semantic_digest(self) -> [u8; 32] {
        semantic_digest(SCALAR_INFO_ID, &self.encode())
    }
}

/// Derives the canonical digest for one exact encoded portable Info value.
///
/// Domain semantic owners use this generic mechanism without moving their
/// value families back into `conduit-core`.
pub fn semantic_digest(info_id: &str, encoded: &[u8]) -> [u8; 32] {
    let mut digest = SemanticDigestBuilder::new(info_id);
    digest.update(encoded);
    digest.finish()
}

/// Incremental form of `semantic_digest` for one encoded value. Chunk
/// boundaries are transport facts and do not enter the value identity.
pub struct SemanticDigestBuilder(Sha256);

impl SemanticDigestBuilder {
    pub fn new(info_id: &str) -> Self {
        let mut hash = Sha256::new();
        hash.update(SEMANTIC_DIGEST_DOMAIN);
        hash.update((info_id.len() as u16).to_le_bytes());
        hash.update(info_id.as_bytes());
        Self(hash)
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub fn finish(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}
