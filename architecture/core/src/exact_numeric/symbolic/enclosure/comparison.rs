//! Independently verified comparison of two exact-denotation enclosures.
use super::{
    ExactNumericRefusal, ExactNumericWork, ExactRational, MathematicalEnclosureEvidenceRefusal,
    MathematicalEnclosureRefusal, MathematicalInterval, PreparedMathematicalEnclosureVerifier,
};

// Keep the bounded rational inline so preparing or copying a policy does
// not require an allocation merely for choosing the tolerance mode.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnclosureComparisonPolicy {
    SourceByteIdentity,
    MathematicalEquality(EnclosureCorrelation),
    WithinAbsoluteTolerance {
        tolerance: ExactRational,
        correlation: EnclosureCorrelation,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnclosureCorrelation {
    /// Use the product of the two verified intervals.
    Independent,
    /// Correlate only after verifying both pinned sources are byte-identical.
    SameCanonicalSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnclosureComparison {
    IdenticalSourceBytes,
    DifferentSourceBytes,
    ProvedEqual,
    ProvedDifferent,
    WithinTolerance,
    OutsideTolerance,
    Indeterminate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnclosureComparisonRefusal {
    InvalidPolicy,
    CorrelationMismatch,
    UnsupportedSymbolicEnclosure,
    Left(MathematicalEnclosureEvidenceRefusal),
    Right(MathematicalEnclosureEvidenceRefusal),
    Numeric(ExactNumericRefusal),
    Arithmetic(MathematicalEnclosureRefusal),
}

pub struct EnclosureComparisonInput<'a> {
    pub envelope: &'a [u8],
    /// Independently obtained canonical MathematicalValue bytes.
    pub expected_source: &'a [u8],
}

/// Both producer policies are pinned in the prepared verifiers. The consumer
/// separately bounds each actual width, total limb work and the comparison.
pub struct PreparedEnclosureComparison {
    left: PreparedMathematicalEnclosureVerifier,
    right: PreparedMathematicalEnclosureVerifier,
    maximum_widths: [ExactRational; 2],
    maximum_work: u64,
    policy: EnclosureComparisonPolicy,
}

impl PreparedEnclosureComparison {
    pub fn new(
        left: PreparedMathematicalEnclosureVerifier,
        right: PreparedMathematicalEnclosureVerifier,
        maximum_widths: [ExactRational; 2],
        maximum_work: u64,
        policy: EnclosureComparisonPolicy,
    ) -> Result<Self, EnclosureComparisonRefusal> {
        if maximum_work == 0
            || maximum_widths.iter().any(|width| width.is_negative())
            || matches!(policy, EnclosureComparisonPolicy::WithinAbsoluteTolerance { tolerance, .. } if tolerance.is_negative())
        {
            return Err(EnclosureComparisonRefusal::InvalidPolicy);
        }
        Ok(Self {
            left,
            right,
            maximum_widths,
            maximum_work,
            policy,
        })
    }

    /// Retained payload, including both independent verifier allocations.
    pub const fn retained_payload_bytes(&self) -> usize {
        self.left.retained_payload_bytes() + self.right.retained_payload_bytes() + size_of::<Self>()
            - 2 * size_of::<PreparedMathematicalEnclosureVerifier>()
    }

    pub fn compare(
        &mut self,
        left: EnclosureComparisonInput<'_>,
        right: EnclosureComparisonInput<'_>,
        work: &mut ExactNumericWork,
    ) -> Result<EnclosureComparison, EnclosureComparisonRefusal> {
        work.with_limit(self.maximum_work, |work| {
            self.compare_inner(left, right, work)
        })
    }

    fn compare_inner(
        &mut self,
        left: EnclosureComparisonInput<'_>,
        right: EnclosureComparisonInput<'_>,
        work: &mut ExactNumericWork,
    ) -> Result<EnclosureComparison, EnclosureComparisonRefusal> {
        use EnclosureComparison as Outcome;
        use EnclosureComparisonPolicy as Policy;
        use EnclosureComparisonRefusal as Refusal;
        let lhs = self
            .left
            .verify(
                left.envelope,
                self.maximum_widths[0],
                Some(left.expected_source),
                work,
            )
            .map_err(|reason| verification_refusal(reason, Refusal::Left))?;
        let rhs = self
            .right
            .verify(
                right.envelope,
                self.maximum_widths[1],
                Some(right.expected_source),
                work,
            )
            .map_err(|reason| verification_refusal(reason, Refusal::Right))?;
        let (correlation, threshold, within, outside) = match self.policy {
            Policy::SourceByteIdentity => {
                return Ok(if same_source(&left, &right, work)? {
                    Outcome::IdenticalSourceBytes
                } else {
                    Outcome::DifferentSourceBytes
                });
            }
            Policy::MathematicalEquality(correlation) => (
                correlation,
                ExactRational::ZERO,
                Outcome::ProvedEqual,
                Outcome::ProvedDifferent,
            ),
            Policy::WithinAbsoluteTolerance {
                correlation,
                tolerance,
            } => (
                correlation,
                tolerance,
                Outcome::WithinTolerance,
                Outcome::OutsideTolerance,
            ),
        };
        if correlation == EnclosureCorrelation::SameCanonicalSource {
            return if same_source(&left, &right, work)? {
                Ok(within)
            } else {
                Err(Refusal::CorrelationMismatch)
            };
        }
        let difference = lhs
            .target()
            .subtract(rhs.target(), work)
            .map_err(Refusal::Arithmetic)?;
        match_threshold(difference, threshold, within, outside, work)
    }
}

impl From<ExactNumericRefusal> for EnclosureComparisonRefusal {
    fn from(error: ExactNumericRefusal) -> Self {
        Self::Numeric(error)
    }
}

fn same_source(
    left: &EnclosureComparisonInput<'_>,
    right: &EnclosureComparisonInput<'_>,
    work: &mut ExactNumericWork,
) -> Result<bool, ExactNumericRefusal> {
    work.charge(left.expected_source.len().max(right.expected_source.len()) as u64)?;
    Ok(left.expected_source == right.expected_source)
}

fn match_threshold(
    difference: MathematicalInterval,
    tolerance: ExactRational,
    within: EnclosureComparison,
    outside: EnclosureComparison,
    work: &mut ExactNumericWork,
) -> Result<EnclosureComparison, EnclosureComparisonRefusal> {
    let negative = tolerance.negated();
    let lower = difference.lower();
    let upper = difference.upper();
    if lower.checked_compare(tolerance, work)?.is_gt()
        || upper.checked_compare(negative, work)?.is_lt()
    {
        Ok(outside)
    } else if !lower.checked_compare(negative, work)?.is_lt()
        && !upper.checked_compare(tolerance, work)?.is_gt()
    {
        Ok(within)
    } else {
        Ok(EnclosureComparison::Indeterminate)
    }
}

fn verification_refusal(
    reason: MathematicalEnclosureEvidenceRefusal,
    side: fn(MathematicalEnclosureEvidenceRefusal) -> EnclosureComparisonRefusal,
) -> EnclosureComparisonRefusal {
    use MathematicalEnclosureRefusal::*;
    match reason {
        MathematicalEnclosureEvidenceRefusal::Enclosure(
            ExactConstantEnclosureUnsupported | UnsupportedTrigonometricEnclosure,
        ) => EnclosureComparisonRefusal::UnsupportedSymbolicEnclosure,
        _ => side(reason),
    }
}
