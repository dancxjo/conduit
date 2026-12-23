//! Prepared symbolic Near production and independent consumption. The record
//! and report are one pair. A frame alone never establishes its own basis.
use super::*;

const ROUNDING: Binary32Rounding = Binary32Rounding::NearestTiesEven;
const LIMITS: ProjectionEvidenceLimits = ProjectionEvidenceLimits {
    source_bytes: MATHEMATICAL_BINARY32_EVIDENCE_SOURCE_MAX_BYTES,
    target_bytes: MATHEMATICAL_BINARY32_EVIDENCE_TARGET_MAX_BYTES,
    detail_bytes: MATHEMATICAL_BINARY32_EVIDENCE_DETAIL_MAX_BYTES,
    policy_bytes: MATHEMATICAL_BINARY32_EVIDENCE_POLICY_MAX_BYTES,
    total_bytes: MATHEMATICAL_NEAR_EVIDENCE_MAX_BYTES,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnclosedRefusal {
    Work,
    Policy,
    Projection(MathematicalQuantityBinary32Refusal),
    Record(NearQuantityEvidenceRefusal),
    Encoding(StructuredInfoRefusal),
    Evidence(ProjectionEvidenceRefusal),
}

pub struct EnclosedProducer {
    projection: PreparedMathematicalQuantityBinary32,
    encoding: PreparedNearEncoding,
    requested: Quantity,
}
impl EnclosedProducer {
    pub const WORK: u64 = MATHEMATICAL_NEAR_PROJECTION_WORK + MATHEMATICAL_NEAR_VALIDATION_WORK;
    pub fn prepare(
        requested: Quantity,
        requirements: MathematicalEnclosureRequirements,
    ) -> Result<Self, EnclosedRefusal> {
        let limit = RationalQuantity::from_quantity(
            requested,
            &mut ExactNumericWork::new(NEAR_NUMERICAL_WORK),
        )
        .map_err(|_| EnclosedRefusal::Policy)?;
        Ok(Self {
            projection: PreparedMathematicalQuantityBinary32::new(
                requirements,
                ROUNDING,
                limit,
                MATHEMATICAL_NEAR_PROJECTION_WORK,
            )
            .map_err(EnclosedRefusal::Projection)?,
            encoding: PreparedNearEncoding::enclosed().map_err(EnclosedRefusal::Encoding)?,
            requested,
        })
    }
    /// Publish only the returned spans. A refused write may dirty staging.
    pub fn produce<'a, 'b>(
        &'a mut self,
        wire: &[u8],
        staging: &'b mut [u8],
        work: &mut NumericalReplayWork,
    ) -> Result<(&'a [u8], &'b [u8]), EnclosedRefusal> {
        work.charge(Self::WORK).map_err(|_| EnclosedRefusal::Work)?;
        let receipt = self
            .projection
            .execute(
                wire,
                &mut ExactNumericWork::new(MATHEMATICAL_NEAR_PROJECTION_WORK),
            )
            .map_err(EnclosedRefusal::Projection)?;
        let record = self
            .encoding
            .encode_enclosed(&receipt, self.requested)
            .map_err(EnclosedRefusal::Encoding)?;
        let n = report(&receipt, self.requested, Evidence::Write(staging))?;
        Ok((record, &staging[..n]))
    }
}

pub struct EnclosedConsumer {
    verifier: PreparedMathematicalNearQuantityVerifier,
    requested: Quantity,
}
impl EnclosedConsumer {
    pub const WORK: u64 =
        MATHEMATICAL_NEAR_VALIDATION_WORK + MATHEMATICAL_NEAR_PROJECTION_WORK + NEAR_NUMERICAL_WORK;
    pub fn prepare(
        requested: Quantity,
        consumer: RationalQuantity,
        requirements: MathematicalEnclosureRequirements,
    ) -> Result<Self, EnclosedRefusal> {
        let verifier = PreparedMathematicalNearQuantityVerifier::new(
            &conduit_semantic_catalog::enclosed_near_quantity_type(),
            requirements,
            ROUNDING,
            consumer,
            Self::WORK,
        )
        .map_err(EnclosedRefusal::Record)?;
        Ok(Self {
            verifier,
            requested,
        })
    }
    pub fn verify(
        &mut self,
        input: &[u8],
        output: &[u8],
        frame: &[u8],
        work: &mut NumericalReplayWork,
    ) -> Result<IeeeF32, EnclosedRefusal> {
        if input.len() > MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES || frame.len() > LIMITS.total_bytes
        {
            return Err(EnclosedRefusal::Evidence(ProjectionEvidenceRefusal::Extent));
        }
        work.charge(Self::WORK).map_err(|_| EnclosedRefusal::Work)?;
        let checked = self
            .verifier
            .verify(
                output,
                QUANTITY_INFO_ID,
                Some(semantic_digest(QUANTITY_INFO_ID, input)),
                &mut ExactNumericWork::new(Self::WORK),
            )
            .map_err(EnclosedRefusal::Record)?;
        let receipt = checked.projection_receipt();
        if checked.requested_limit().encode() != self.requested.encode()
            || receipt.source().encoded() != input
            || receipt.error() != checked.claim()
        {
            return Err(EnclosedRefusal::Policy);
        }
        report(receipt, self.requested, Evidence::Read(frame))?;
        Ok(checked.target())
    }
}
enum Evidence<'a> {
    Write(&'a mut [u8]),
    Read(&'a [u8]),
    Check,
}
fn report(
    receipt: &BorrowedMathematicalQuantityBinary32<'_>,
    requested: Quantity,
    evidence: Evidence<'_>,
) -> Result<usize, EnclosedRefusal> {
    let policy = MathematicalQuantityBinary32Policy {
        maximum_error: receipt.maximum_error(),
        rounding: ROUNDING,
    };
    let codec = MathematicalQuantityBinary32EvidenceCodec::new(policy);
    let source = receipt.source();
    let ids = ProjectionIds::new(
        source.encoded(),
        receipt.midpoint().source(),
        requested,
        Some(receipt.midpoint()),
    );
    let target = receipt.target();
    let facts = receipt.facts();
    let domain = MathematicalQuantityBinary32Domain::new();
    if !policy.permits(receipt, &target, &facts) {
        return Err(EnclosedRefusal::Policy);
    }
    let mut input = report_input(&domain, receipt, &target, &facts, &ids);
    input.basis.requested_route = text(conduit_semantic_catalog::ENCLOSED_NEAR_KIND);
    let report =
        ProjectionReport::new(&domain, &policy, input).map_err(|_| EnclosedRefusal::Policy)?;
    report
        .require_bound_policy(policy.identity(), codec.configuration_digest())
        .map_err(|_| EnclosedRefusal::Policy)?;
    match evidence {
        Evidence::Check => Ok(0),
        Evidence::Write(buf) => encode_projection_evidence(&report, &codec, LIMITS, buf),
        Evidence::Read(bytes) => {
            verify_projection_evidence(&report, &codec, LIMITS, bytes).map(|_| bytes.len())
        }
    }
    .map_err(EnclosedRefusal::Evidence)
}

#[cfg(test)]
#[path = "enclosed_tests.rs"]
mod tests;

pub(crate) fn requirements() -> MathematicalEnclosureRequirements {
    let mut work = ExactNumericWork::new(NEAR_NUMERICAL_WORK);
    MathematicalEnclosureRequirements {
        maximum_width: ExactRational::ratio(1, 100_000_000_000_000_000, &mut work).unwrap(),
        maximum_leaf_width: ExactRational::ratio(1, 100_000_000_000_000_000_000, &mut work)
            .unwrap(),
        maximum_constant_terms: 32,
        maximum_root_refinements: 64,
        maximum_scratch_payload_bytes: 131072,
        maximum_retained_payload_bytes: 131072,
    }
}

pub(super) fn evaluate(
    projection: &mut PreparedMathematicalQuantityBinary32,
    encoding: &mut PreparedNearEncoding,
    requested: Quantity,
    wire: &[u8],
    staging: Option<&mut [u8]>,
) -> Result<usize, NearRefusal> {
    use MathematicalQuantityBinary32Refusal as R;
    let receipt = projection
        .execute(
            wire,
            &mut ExactNumericWork::new(MATHEMATICAL_NEAR_PROJECTION_WORK),
        )
        .map_err(|why| match why {
            R::Numeric(n)
            | R::Enclosure(MathematicalQuantityEnclosureRefusal::Numeric(n))
            | R::Enclosure(MathematicalQuantityEnclosureRefusal::Enclosure(
                MathematicalEnclosureRefusal::Numeric(n),
            )) => numeric(n),
            R::Rounding(why) => super::projection(why),
            R::PhysicalToleranceMismatch | R::NegativeTolerance => NearRefusal::Physical,
            R::ToleranceExceeded => NearRefusal::Tolerance,
            R::RetainedStorageLimit => NearRefusal::Extent,
            R::Enclosure(_) => NearRefusal::UnsupportedCoordinate,
        })?;
    encoding
        .encode_enclosed(&receipt, requested)
        .map_err(|_| NearRefusal::Encoding)?;
    report(
        &receipt,
        requested,
        staging.map_or(Evidence::Check, Evidence::Write),
    )
    .map_err(|why| match why {
        EnclosedRefusal::Evidence(
            ProjectionEvidenceRefusal::BufferTooSmall | ProjectionEvidenceRefusal::Extent,
        ) => NearRefusal::Extent,
        EnclosedRefusal::Policy => NearRefusal::Tolerance,
        _ => NearRefusal::Encoding,
    })
}
