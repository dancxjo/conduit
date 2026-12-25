//! Consumer admission for independently replayed closed-source certificates.
use super::*;

pub enum NumericalPrecisionDemand {
    Exact,
    Absolute(ExactRational),
    Relative(ExactRational),
    Ulps {
        reference: NumericalUlpReference,
        maximum: u32,
    },
}

pub enum NumericalUlpReference {
    Binary32,
    Binary64,
}

pub enum NumericalRangeDemand {
    Represented {
        lower: ExactRational,
        upper: ExactRational,
    },
    DynamicInputDomain {
        lower: ExactRational,
        upper: ExactRational,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NumericalOverflowDemand {
    Refuse,
    Wrap,
    Saturate,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NumericalReproducibilityDemand {
    CanonicalCertificateReplay,
    CrossHostExecution,
}

pub struct NumericalConsumerDemand {
    pub precision: NumericalPrecisionDemand,
    /// Exact algorithm identity includes its rounding law where applicable.
    pub algorithm: NumericalAlgorithm,
    pub range: NumericalRangeDemand,
    pub overflow: NumericalOverflowDemand,
    pub reproducibility: NumericalReproducibilityDemand,
    pub maximum_admitted_limb_work: u64,
    /// Certificate-owned resident payload, excluding allocator overhead,
    /// host storage and stack. This does not reserve memory.
    pub maximum_retained_payload_bytes: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NumericalDemandRefusal {
    UnsupportedPrecision,
    UnsupportedDomain,
    UnsupportedOverflow,
    UnsupportedReproducibility,
    InvalidRange,
    Range,
    Algorithm,
    Work,
    Backing,
    Certificate(NumericalRealizationRefusal),
}

impl From<ExactNumericRefusal> for NumericalDemandRefusal {
    fn from(error: ExactNumericRefusal) -> Self {
        Self::Certificate(error.into())
    }
}

impl NumericalConsumerDemand {
    /// Replays the supplied property under the caller's independent verification
    /// budget. The demand's work ceiling applies to the selected certificate's
    /// admitted work, not to this verification call.
    pub fn verify(
        &self,
        requested: &NumericalRealizationRequest,
        property: &StructuredConfigurationValue,
        work: &mut ExactNumericWork,
    ) -> Result<PreparedNumericalRealization, NumericalDemandRefusal> {
        use NumericalDemandRefusal as R;
        let maximum = match self.precision {
            NumericalPrecisionDemand::Exact => ExactRational::ZERO,
            NumericalPrecisionDemand::Absolute(limit) => limit,
            _ => return Err(R::UnsupportedPrecision),
        };
        if maximum.is_negative() {
            return Err(R::Certificate(
                NumericalRealizationRefusal::NegativeTolerance,
            ));
        }
        let NumericalRangeDemand::Represented { lower, upper } = self.range else {
            return Err(R::UnsupportedDomain);
        };
        if lower.checked_compare(upper, work)?.is_gt() {
            return Err(R::InvalidRange);
        }
        if self.overflow != NumericalOverflowDemand::Refuse {
            return Err(R::UnsupportedOverflow);
        }
        if self.reproducibility != NumericalReproducibilityDemand::CanonicalCertificateReplay {
            return Err(R::UnsupportedReproducibility);
        }
        let prepared =
            PreparedNumericalRealization::from_property(property, work).map_err(R::Certificate)?;
        prepared.admits(requested, work).map_err(R::Certificate)?;
        if prepared.algorithm() != self.algorithm {
            return Err(R::Algorithm);
        }
        if prepared
            .maximum_error()
            .checked_compare(maximum, work)?
            .is_gt()
        {
            return Err(R::Certificate(
                NumericalRealizationRefusal::ToleranceExceeded,
            ));
        }
        if prepared.admitted_limb_work() > self.maximum_admitted_limb_work {
            return Err(R::Work);
        }
        if prepared.retained_payload_bytes() > self.maximum_retained_payload_bytes {
            return Err(R::Backing);
        }
        let check = |q: ExactRational, work: &mut ExactNumericWork| {
            if q.checked_compare(lower, work)?.is_lt() || q.checked_compare(upper, work)?.is_gt() {
                return Err(R::Range);
            }
            Ok(())
        };
        match prepared.target() {
            NumericalTarget::ExactRational(value) => check(**value, work)?,
            NumericalTarget::OutwardI64(interval) => {
                for bound in [interval.lower(), interval.upper()] {
                    let value = bound.signed().map_err(|_| {
                        R::Certificate(NumericalRealizationRefusal::InvalidCertificate)
                    })?;
                    check(ExactRational::from_i128(value), work)?;
                }
            }
            NumericalTarget::Binary64(value) => {
                check(ExactRational::from_binary64(value.target(), work)?, work)?;
            }
            NumericalTarget::EnclosedBinary64(value) => {
                let interval = value.enclosure().target();
                check(interval.lower(), work)?;
                check(interval.upper(), work)?;
                check(
                    ExactRational::from_binary64(value.rounded().target(), work)?,
                    work,
                )?;
            }
        }
        Ok(prepared)
    }
}
