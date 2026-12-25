//! Consumer admission for independently replayed closed-source certificates.
use super::*;
mod codec;

pub const NUMERICAL_DEMAND_KEY: &str = "numerical-demand";
/// Checked law marker: a declared requirement belongs to the producer of this
/// consuming Gear's sole direct Value input, not to a fabricated local offer.
pub fn numerical_consumer_demand_profile() -> crate::KindId {
    crate::kind_id("numeric/consumer-demand@1")
}
pub const NUMERICAL_DEMAND_MAX_WORK: u64 = 100_000_000;
pub const NUMERICAL_DEMAND_MAX_BACKING: usize = 2_000_000;
pub const NUMERICAL_DEMAND_MAX_BYTES: u32 = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericalRepresentationDemand {
    Any,
    ExactRational,
    OutwardI64,
    Binary64,
    EnclosedBinary64,
    FixedPoint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumericalDemandPolicy {
    Inherited,
    Explicit(Box<NumericalConsumerDemand>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumericalPrecisionDemand {
    Inherited,
    Exact,
    Absolute(ExactRational),
    Relative(ExactRational),
    Ulps {
        reference: NumericalUlpReference,
        maximum: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericalUlpReference {
    Binary32,
    Binary64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumericalRangeDemand {
    Unrestricted,
    Represented {
        lower: ExactRational,
        upper: ExactRational,
    },
    DynamicInputDomain {
        lower: ExactRational,
        upper: ExactRational,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericalOverflowDemand {
    Refuse,
    Wrap,
    Saturate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericalReproducibilityDemand {
    CanonicalCertificateReplay,
    CrossHostExecution,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumericalConsumerDemand {
    pub precision: NumericalPrecisionDemand,
    /// An eligible representation family is a constraint, never a selected Back.
    pub representation: NumericalRepresentationDemand,
    pub rounding: Option<Binary64Rounding>,
    pub range: NumericalRangeDemand,
    pub overflow: NumericalOverflowDemand,
    pub reproducibility: NumericalReproducibilityDemand,
    pub maximum_admitted_limb_work: u64,
    /// Certificate-owned resident payload, excluding allocator overhead,
    /// host storage and stack. This does not reserve memory.
    pub maximum_retained_payload_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericalDemandRefusal {
    UnsupportedPrecision,
    UnsupportedDomain,
    UnsupportedOverflow,
    UnsupportedReproducibility,
    InvalidRange,
    Range,
    Algorithm,
    Rounding,
    InvalidPolicy,
    ConflictingPrecision,
    IncompatibleRepresentation,
    IncompatibleRounding,
    IncompatibleRange,
    Work,
    Backing,
    Certificate(NumericalRealizationRefusal),
}

impl From<ExactNumericRefusal> for NumericalDemandRefusal {
    fn from(error: ExactNumericRefusal) -> Self {
        Self::Certificate(error.into())
    }
}

impl NumericalDemandPolicy {
    /// Cumulative hard constraints on one realized value. This is intersection,
    /// not negotiation or a per-Cord alternative realization. Original policies
    /// stay in their checked configurations; this is only the admission view.
    #[inline(never)]
    pub fn cumulative<'a>(
        requested: &NumericalRealizationRequest,
        policies: impl IntoIterator<Item = &'a Self>,
        work: &mut ExactNumericWork,
    ) -> Result<Self, NumericalDemandRefusal> {
        use NumericalDemandRefusal as R;
        use NumericalRepresentationDemand as F;
        let mut explicit = false;
        let mut maximum = requested.maximum_error();
        let mut representation = F::Any;
        let mut rounding = None;
        let mut range: Option<(ExactRational, ExactRational)> = None;
        let mut maximum_work = NUMERICAL_DEMAND_MAX_WORK;
        let mut maximum_backing = NUMERICAL_DEMAND_MAX_BACKING;
        for policy in policies {
            let Self::Explicit(demand) = policy else {
                continue;
            };
            explicit = true;
            let required = demand.maximum_error(requested, work)?;
            if required.checked_compare(maximum, work)?.is_lt() {
                maximum = required;
            }
            if demand.representation != F::Any {
                if representation != F::Any && representation != demand.representation {
                    return Err(R::IncompatibleRepresentation);
                }
                representation = demand.representation;
            }
            if let Some(required) = demand.rounding {
                if rounding.is_some_and(|mode| mode != required) {
                    return Err(R::IncompatibleRounding);
                }
                rounding = Some(required);
            }
            if let NumericalRangeDemand::Represented { lower, upper } = demand.range {
                range = Some(match range {
                    None => (lower, upper),
                    Some((prior_lower, prior_upper)) => {
                        let lower = if lower.checked_compare(prior_lower, work)?.is_gt() {
                            lower
                        } else {
                            prior_lower
                        };
                        let upper = if upper.checked_compare(prior_upper, work)?.is_lt() {
                            upper
                        } else {
                            prior_upper
                        };
                        if lower.checked_compare(upper, work)?.is_gt() {
                            return Err(R::IncompatibleRange);
                        }
                        (lower, upper)
                    }
                });
            }
            maximum_work = maximum_work.min(policy.admitted_work());
            maximum_backing = maximum_backing.min(policy.admitted_backing());
        }
        if rounding.is_some()
            && matches!(
                representation,
                F::ExactRational | F::OutwardI64 | F::FixedPoint
            )
        {
            return Err(R::IncompatibleRounding);
        }
        if !explicit {
            return Ok(Self::Inherited);
        }
        Ok(Self::Explicit(Box::new(NumericalConsumerDemand {
            precision: NumericalPrecisionDemand::Absolute(maximum),
            representation,
            rounding,
            range: range.map_or(NumericalRangeDemand::Unrestricted, |(lower, upper)| {
                NumericalRangeDemand::Represented { lower, upper }
            }),
            overflow: NumericalOverflowDemand::Refuse,
            reproducibility: NumericalReproducibilityDemand::CanonicalCertificateReplay,
            maximum_admitted_limb_work: maximum_work,
            maximum_retained_payload_bytes: maximum_backing,
        })))
    }
    pub fn admitted_work(&self) -> u64 {
        match self {
            Self::Inherited => NUMERICAL_DEMAND_MAX_WORK,
            Self::Explicit(d) => d.maximum_admitted_limb_work.min(NUMERICAL_DEMAND_MAX_WORK),
        }
    }
    pub fn admitted_backing(&self) -> usize {
        match self {
            Self::Inherited => NUMERICAL_DEMAND_MAX_BACKING,
            Self::Explicit(d) => d
                .maximum_retained_payload_bytes
                .min(NUMERICAL_DEMAND_MAX_BACKING),
        }
    }
    pub fn maximum_error(
        &self,
        requested: &NumericalRealizationRequest,
        work: &mut ExactNumericWork,
    ) -> Result<ExactRational, NumericalDemandRefusal> {
        match self {
            Self::Inherited => Ok(requested.maximum_error()),
            Self::Explicit(d) => d.maximum_error(requested, work),
        }
    }
    pub fn allows_algorithm(
        &self,
        algorithm: NumericalAlgorithm,
    ) -> Result<(), NumericalDemandRefusal> {
        match self {
            Self::Inherited => Ok(()),
            Self::Explicit(d) => d.allows_algorithm(algorithm),
        }
    }
    /// Check the independent certificate rather than the requested tolerance.
    pub fn admits(
        &self,
        requested: &NumericalRealizationRequest,
        prepared: &PreparedNumericalRealization,
        work: &mut ExactNumericWork,
    ) -> Result<(), NumericalDemandRefusal> {
        use NumericalDemandRefusal as R;
        prepared.admits(requested, work).map_err(R::Certificate)?;
        if prepared.admitted_limb_work() > self.admitted_work() {
            return Err(R::Work);
        }
        if prepared.retained_payload_bytes() > self.admitted_backing() {
            return Err(R::Backing);
        }
        match self {
            Self::Inherited => Ok(()),
            Self::Explicit(d) => d.admits(requested, prepared, work),
        }
    }
}

impl NumericalConsumerDemand {
    pub fn maximum_error(
        &self,
        requested: &NumericalRealizationRequest,
        work: &mut ExactNumericWork,
    ) -> Result<ExactRational, NumericalDemandRefusal> {
        use NumericalDemandRefusal as R;
        let maximum = match self.precision {
            NumericalPrecisionDemand::Inherited => requested.maximum_error(),
            NumericalPrecisionDemand::Exact => ExactRational::ZERO,
            NumericalPrecisionDemand::Absolute(limit) => limit,
            _ => return Err(R::UnsupportedPrecision),
        };
        if maximum.is_negative() {
            return Err(R::Certificate(
                NumericalRealizationRefusal::NegativeTolerance,
            ));
        }
        if maximum
            .checked_compare(requested.maximum_error(), work)?
            .is_gt()
        {
            return Err(R::ConflictingPrecision);
        }
        match self.range {
            NumericalRangeDemand::Unrestricted => {}
            NumericalRangeDemand::Represented { lower, upper } => {
                if lower.checked_compare(upper, work)?.is_gt() {
                    return Err(R::InvalidRange);
                }
            }
            NumericalRangeDemand::DynamicInputDomain { .. } => return Err(R::UnsupportedDomain),
        }
        if self.overflow != NumericalOverflowDemand::Refuse {
            return Err(R::UnsupportedOverflow);
        }
        if self.reproducibility != NumericalReproducibilityDemand::CanonicalCertificateReplay {
            return Err(R::UnsupportedReproducibility);
        }
        Ok(maximum)
    }
    pub fn allows_algorithm(
        &self,
        algorithm: NumericalAlgorithm,
    ) -> Result<(), NumericalDemandRefusal> {
        use NumericalDemandRefusal as R;
        use NumericalRepresentationDemand as F;
        let (family, rounding) = match algorithm {
            NumericalAlgorithm::ExactRational => (F::ExactRational, None),
            NumericalAlgorithm::OutwardI64 => (F::OutwardI64, None),
            NumericalAlgorithm::Binary64 { rounding } => (F::Binary64, Some(rounding)),
            NumericalAlgorithm::EnclosedBinary64 { rounding } => {
                (F::EnclosedBinary64, Some(rounding))
            }
        };
        if self.representation != F::Any && self.representation != family {
            return Err(R::Algorithm);
        }
        if self.rounding.is_some() && self.rounding != rounding {
            return Err(R::Rounding);
        }
        Ok(())
    }
    /// Replay in a caller-owned verification budget. No selected offer can
    /// increase the independent ceiling; retained certificate payload is not Host memory.
    pub fn verify(
        &self,
        requested: &NumericalRealizationRequest,
        property: &StructuredConfigurationValue,
        work: &mut ExactNumericWork,
    ) -> Result<PreparedNumericalRealization, NumericalDemandRefusal> {
        let prepared = PreparedNumericalRealization::from_property(property, work)
            .map_err(NumericalDemandRefusal::Certificate)?;
        self.admits(requested, &prepared, work)?;
        Ok(prepared)
    }
    pub fn admits(
        &self,
        requested: &NumericalRealizationRequest,
        prepared: &PreparedNumericalRealization,
        work: &mut ExactNumericWork,
    ) -> Result<(), NumericalDemandRefusal> {
        use NumericalDemandRefusal as R;
        let maximum = self.maximum_error(requested, work)?;
        prepared.admits(requested, work).map_err(R::Certificate)?;
        self.allows_algorithm(prepared.algorithm())?;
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
        let NumericalRangeDemand::Represented { lower, upper } = self.range else {
            return Ok(());
        };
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
                check(ExactRational::from_binary64(value.target(), work)?, work)?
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
        Ok(())
    }
}

impl From<NumericalDemandRefusal> for NumericalRealizationRefusal {
    fn from(value: NumericalDemandRefusal) -> Self {
        use NumericalDemandRefusal as D;
        match value {
            D::Certificate(error) => error,
            D::UnsupportedPrecision => Self::DemandPrecisionUnavailable,
            D::UnsupportedDomain => Self::DemandDomainUnavailable,
            D::UnsupportedOverflow => Self::DemandOverflowUnavailable,
            D::UnsupportedReproducibility => Self::DemandReproducibilityUnavailable,
            D::InvalidRange => Self::DemandInvalidRange,
            D::Range => Self::DemandRange,
            D::Algorithm => Self::DemandAlgorithm,
            D::Rounding => Self::DemandRounding,
            D::Work => Self::DemandWork,
            D::Backing => Self::DemandBacking,
            D::InvalidPolicy => Self::DemandInvalidPolicy,
            D::ConflictingPrecision => Self::DemandConflictingPrecision,
            D::IncompatibleRepresentation => Self::DemandIncompatibleRepresentation,
            D::IncompatibleRounding => Self::DemandIncompatibleRounding,
            D::IncompatibleRange => Self::DemandIncompatibleRange,
        }
    }
}
