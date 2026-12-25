//! Explicit family change from signed cycles per second to angular velocity.
//! The exact relation is one turn per cycle. Zero is canonical rational zero
//! in either reference. No physical coordinate conversion grants this law.
use crate::*;
use alloc::vec::Vec;

pub const CYCLIC_TO_ANGULAR_LAW: &str = "physical/cyclic-to-angular-one-turn-per-cycle@1";
pub const ANGULAR_FREQUENCY_EVIDENCE_MAX_BYTES: usize = CYCLIC_TO_ANGULAR_LAW.len()
    + UNIT_ENCODED_LEN
    + 12
    + 2 * QUANTITY_VALUE_MAX_ENCODED_BYTES
    + MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CyclicFrequencyRefusal {
    Input(QuantityValueContractRefusal),
    Source(QuantityValueRefusal),
    Unit,
    Physical(RationalQuantityRefusal),
    Numeric(ExactNumericRefusal),
    Symbolic(MathematicalValueRefusal),
    Target(MathematicalQuantityRefusal),
    Storage,
    Output,
    Evidence,
    ForeignResult,
}
use CyclicFrequencyRefusal as R;

/// The delivery and evidence buffers are separate from all prepared scratch.
pub struct PreparedCyclicFrequency {
    builder: PreparedMathematicalValueBuilder,
    turns: Vec<u8>,
    coordinate: Vec<u8>,
    radians: Vec<u8>,
}

impl PreparedCyclicFrequency {
    pub fn new(limit: u32) -> Result<Self, R> {
        let extra = core::mem::size_of::<Self>()
            - core::mem::size_of::<PreparedMathematicalValueBuilder>()
            + QUANTITY_VALUE_MAX_ENCODED_BYTES
            + MATHEMATICAL_VALUE_MAX_ENCODED_BYTES
            + MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES;
        let remaining = (limit as usize).checked_sub(extra).ok_or(R::Storage)?;
        let this = Self {
            builder: PreparedMathematicalValueBuilder::new(
                remaining as u32,
                MATHEMATICAL_VALUE_MAX_ENCODED_BYTES,
            )
            .map_err(R::Symbolic)?,
            turns: alloc::vec![0;QUANTITY_VALUE_MAX_ENCODED_BYTES],
            coordinate: alloc::vec![0;MATHEMATICAL_VALUE_MAX_ENCODED_BYTES],
            radians: alloc::vec![0;MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES],
        };
        if this.retained_payload_bytes() > limit as usize {
            return Err(R::Storage);
        }
        Ok(this)
    }
    pub fn retained_payload_bytes(&self) -> usize {
        core::mem::size_of::<Self>() - core::mem::size_of::<PreparedMathematicalValueBuilder>()
            + self.builder.retained_payload_bytes()
            + self.turns.capacity()
            + self.coordinate.capacity()
            + self.radians.capacity()
    }

    fn derive(
        &mut self,
        input: &[u8],
        unit: Unit,
        work: &mut ExactNumericWork,
    ) -> Result<(usize, usize), R> {
        if unit != Unit::TurnPerSecond && unit != Unit::RadianPerSecond {
            return Err(R::Unit);
        }
        let hz = QuantityValueProfile::Exact
            .decode(FREQUENCY_INFO_ID, input, work)
            .map_err(R::Input)?
            .rational(work)
            .map_err(R::Source)?
            .convert_to_unit(Unit::Hertz, work)
            .map_err(R::Physical)?;
        let turns =
            RationalQuantity::new(hz.coordinate(), Unit::TurnPerSecond, QuantityRole::Linear)
                .map_err(R::Physical)?;
        let n = encode_rational_quantity_value(turns, &mut self.turns).map_err(R::Source)?;
        if unit == Unit::TurnPerSecond {
            return Ok((n, 0));
        }
        let factor = turns
            .coordinate()
            .checked_multiply(ExactRational::from_i128(2), work)
            .map_err(R::Numeric)?;
        let b = &mut self.builder;
        b.reset();
        let root = if factor == ExactRational::ZERO {
            b.insert(MathematicalNode::Rational(factor), work)
                .map_err(R::Symbolic)?
        } else {
            let pi = b.insert(MathematicalNode::Pi, work).map_err(R::Symbolic)?;
            if factor == ExactRational::ONE {
                pi
            } else {
                let k = b
                    .insert(MathematicalNode::Rational(factor), work)
                    .map_err(R::Symbolic)?;
                b.insert(MathematicalNode::Multiply(k, pi), work)
                    .map_err(R::Symbolic)?
            }
        };
        let m = b
            .encode(root, &mut self.coordinate, work)
            .map_err(R::Symbolic)?;
        let value =
            MathematicalValueView::decode(&self.coordinate[..m], work).map_err(R::Symbolic)?;
        let r = encode_mathematical_quantity_value(
            &value,
            unit,
            QuantityRole::Linear,
            &mut self.radians,
            work,
        )
        .map_err(R::Target)?;
        Ok((n, r))
    }

    /// Fixed law, canonical requested Unit, then three u32 length-prefixed
    /// frames: original Frequency, canonical turn rate, and selected result.
    /// Both destination extents and work are checked before either write.
    pub fn execute(
        &mut self,
        input: &[u8],
        unit: Unit,
        output: &mut [u8],
        evidence: &mut [u8],
        work: &mut ExactNumericWork,
    ) -> Result<(usize, usize), R> {
        let (n, r) = self.derive(input, unit, work)?;
        let turns = &self.turns[..n];
        let result = if r == 0 { turns } else { &self.radians[..r] };
        let prefix = CYCLIC_TO_ANGULAR_LAW.len();
        let total = prefix + UNIT_ENCODED_LEN + 12 + input.len() + n + result.len();
        if output.len() < result.len() {
            return Err(R::Output);
        }
        if evidence.len() < total {
            return Err(R::Evidence);
        }
        work.charge((total + result.len()) as u64)
            .map_err(R::Numeric)?;
        evidence[..prefix].copy_from_slice(CYCLIC_TO_ANGULAR_LAW.as_bytes());
        let mut at = prefix + UNIT_ENCODED_LEN;
        evidence[prefix..at].copy_from_slice(&unit.encode());
        for frame in [input, turns, result] {
            evidence[at..at + 4].copy_from_slice(&(frame.len() as u32).to_le_bytes());
            at += 4;
            evidence[at..at + frame.len()].copy_from_slice(frame);
            at += frame.len();
        }
        output[..result.len()].copy_from_slice(result);
        Ok((result.len(), total))
    }

    /// Recompute from the consumer's independent input and Unit selection.
    /// No field in the supplied record grants a law or selects a target.
    pub fn verify(
        &mut self,
        input: &[u8],
        unit: Unit,
        output: &[u8],
        evidence: &[u8],
        work: &mut ExactNumericWork,
    ) -> Result<(), R> {
        if evidence.len() > ANGULAR_FREQUENCY_EVIDENCE_MAX_BYTES {
            return Err(R::Evidence);
        }
        let (n, r) = self.derive(input, unit, work)?;
        let turns = &self.turns[..n];
        let result = if r == 0 { turns } else { &self.radians[..r] };
        work.charge((evidence.len() + result.len()) as u64)
            .map_err(R::Numeric)?;
        if output != result {
            return Err(R::ForeignResult);
        }
        let mut rest = evidence
            .strip_prefix(CYCLIC_TO_ANGULAR_LAW.as_bytes())
            .and_then(|s| s.strip_prefix(unit.encode().as_slice()))
            .ok_or(R::Evidence)?;
        for expected in [input, turns, result] {
            rest = rest
                .strip_prefix(&(expected.len() as u32).to_le_bytes())
                .and_then(|s| s.strip_prefix(expected))
                .ok_or(R::Evidence)?;
        }
        if rest.is_empty() {
            Ok(())
        } else {
            Err(R::Evidence)
        }
    }
}
