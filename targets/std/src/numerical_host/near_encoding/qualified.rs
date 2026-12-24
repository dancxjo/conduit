//! Canonical @5 staging and independent replay. No externally visible prefix
//! on failure. The consumer supplies its own admitted program and boundary.
use super::*;
use conduit_core::projection::{ProjectionBasis, ProjectionEvidenceRefusal};
use conduit_plot::{
    PreparedQualifiedQuantityBinary64, QualifiedQuantityBinary64EvidenceRefusal,
    QualifiedQuantityBinary64Refusal, QualifiedQuantityBinary64Result,
    QualifiedQuantityBinary64Target,
};
use conduit_semantic_catalog::qualified_near_quantity_type;
use validate_canonical_structured_value as checked;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QualifiedRecordRefusal {
    Extent,
    Schema,
    Malformed,
    ArtifactMismatch,
    IncomingMismatch,
    InvalidConsumerLimit,
    InsufficientTolerance,
    ConsumerArithmetic(RationalQuantityRefusal),
    RecordMismatch,
    Computation(QualifiedQuantityBinary64Refusal),
    Evidence(QualifiedQuantityBinary64EvidenceRefusal),
}
use QualifiedRecordRefusal as E;

enum ExpectedIncoming<'a> {
    Bytes(&'a [u8]),
    Digest([u8; 32]),
}

pub(crate) fn incoming_digest(input: &[u8]) -> [u8; 32] {
    semantic_digest("std/qualified-cord-incoming@1", input)
}

impl From<StructuredInfoRefusal> for E {
    fn from(reason: StructuredInfoRefusal) -> Self {
        match reason {
            StructuredInfoRefusal::LeafTooLarge
            | StructuredInfoRefusal::CanonicalEncodingTooLarge => Self::Extent,
            _ => Self::Malformed,
        }
    }
}

pub struct PreparedQualifiedRecord {
    maximum_bytes: usize,
    schema: Vec<u8>,
    evidence: Vec<u8>,
    report: PreparedStructuredComposer,
    source: PreparedStructuredComposer,
    wire: PreparedStructuredComposer,
    requested: PreparedStructuredComposer,
    unit: PreparedStructuredComposer,
    limit: PreparedStructuredComposer,
    error: PreparedStructuredComposer,
    target: PreparedStructuredComposer,
    program: PreparedStructuredComposer,
    incoming: PreparedStructuredComposer,
    computation: PreparedStructuredComposer,
    representation: PreparedStructuredComposer,
    result: PreparedStructuredComposer,
    role: [Vec<u8>; 2],
    claim: [Vec<u8>; 2],
    rounding: [Vec<u8>; 4],
}
const NUMBER: usize = 2 + EXACT_RATIONAL_MAX_ENCODED_BYTES;
fn number(composer: &mut PreparedStructuredComposer, value: ExactRational) -> Result<&[u8], E> {
    let mut bytes = [0; NUMBER];
    let n = MathematicalValue::rational(value)
        .encode(&mut bytes)
        .map_err(|_| E::Extent)?;
    Ok(composer.leaf(&bytes[..n])?)
}
impl PreparedQualifiedRecord {
    pub fn new(maximum_bytes: usize) -> Result<Self, E> {
        let ty = qualified_near_quantity_type();
        let schema = ty.canonical_bytes()?;
        if maximum_bytes <= schema.len() || maximum_bytes > MAXIMUM_STRUCTURED_CANONICAL_BYTES {
            return Err(E::Extent);
        }
        let rep = field(&ty, "representation");
        let comp = case(&rep, "binary64_computation");
        let rounding = field(&comp, "rounding");
        let role = field(&ty, "role");
        let claim = field(&ty, "claim");
        let artifact = maximum_bytes.min(MAXIMUM_STRUCTURED_LEAF_BYTES);
        Ok(Self {
            maximum_bytes,
            schema,
            evidence: vec![0; artifact],
            report: leaf(&field(&ty, "projection-evidence"), artifact)?,
            source: leaf(&field(&ty, "source"), NUMBER)?,
            wire: leaf(
                &field(&ty, "source-wire"),
                RATIONAL_QUANTITY_MAX_ENCODED_BYTES,
            )?,
            requested: leaf(&field(&ty, "requested-limit"), QUANTITY_ENCODED_LEN)?,
            unit: leaf(&field(&ty, "unit"), UNIT_ENCODED_LEN)?,
            limit: leaf(&field(&ty, "limit"), NUMBER)?,
            error: leaf(&field(&ty, "maximum-error"), NUMBER)?,
            target: leaf(&field(&comp, "target"), 8)?,
            program: leaf(&field(&comp, "program"), artifact)?,
            incoming: leaf(&field(&comp, "incoming"), NEAR_QUANTITY_EVIDENCE_MAX_BYTES)?,
            computation: PreparedStructuredComposer::new(&comp, maximum_bytes)?,
            representation: PreparedStructuredComposer::new(&rep, maximum_bytes)?,
            result: PreparedStructuredComposer::new(&ty, maximum_bytes)?,
            role: [tag(&role, "linear")?, tag(&role, "delta")?],
            claim: [
                tag(&claim, "exact_distance")?,
                tag(&claim, "certified_bound")?,
            ],
            rounding: [
                tag(&rounding, "nearest_ties_even")?,
                tag(&rounding, "toward_zero")?,
                tag(&rounding, "toward_positive")?,
                tag(&rounding, "toward_negative")?,
            ],
        })
    }
    pub fn prepared_heap_bytes(&self) -> usize {
        self.schema.capacity()
            + self.evidence.capacity()
            + self
                .role
                .iter()
                .chain(&self.claim)
                .chain(&self.rounding)
                .map(Vec::capacity)
                .sum::<usize>()
            + [
                &self.report,
                &self.source,
                &self.wire,
                &self.requested,
                &self.unit,
                &self.limit,
                &self.error,
                &self.target,
                &self.program,
                &self.incoming,
                &self.computation,
                &self.representation,
                &self.result,
            ]
            .iter()
            .map(|c| c.prepared_heap_bytes())
            .sum::<usize>()
    }
    pub fn stage(
        &mut self,
        value: &QualifiedQuantityBinary64Result<'_>,
        basis: ProjectionBasis<'_>,
    ) -> Result<&[u8], E> {
        let n = value
            .encode_evidence(basis, &mut self.evidence)
            .map_err(|err| match err {
                QualifiedQuantityBinary64EvidenceRefusal::Transport(
                    ProjectionEvidenceRefusal::Extent | ProjectionEvidenceRefusal::BufferTooSmall,
                ) => E::Extent,
                _ => E::Evidence(err),
            })?;
        let alg = value.algorithm();
        let role = match value.source().role() {
            QuantityRole::Linear => 0,
            QuantityRole::Delta => 1,
            QuantityRole::Point => return Err(E::Malformed),
        };
        let claim = usize::from(matches!(alg.error(), Binary64ErrorClaim::CertifiedBound(_)));
        let rounding = match alg.rounding() {
            Binary64Rounding::NearestTiesEven => 0,
            Binary64Rounding::TowardZero => 1,
            Binary64Rounding::TowardPositive => 2,
            Binary64Rounding::TowardNegative => 3,
        };
        let mut wire = [0; RATIONAL_QUANTITY_MAX_ENCODED_BYTES];
        let len =
            encode_rational_quantity_value(value.source(), &mut wire).map_err(|_| E::Extent)?;
        let comp = self.computation.record(&[
            checked(self.incoming.leaf(value.incoming_evidence())?)?,
            checked(self.program.leaf(value.canonical_program())?)?,
            checked(&self.rounding[rounding])?,
            checked(self.target.leaf(&alg.target().bits().to_le_bytes())?)?,
        ])?;
        let rep = self
            .representation
            .variant("binary64_computation", checked(comp)?)?;
        Ok(self.result.record(&[
            checked(&self.claim[claim])?,
            checked(number(&mut self.limit, alg.maximum_error())?)?,
            checked(number(&mut self.error, alg.error().maximum())?)?,
            checked(self.report.leaf(&self.evidence[..n])?)?,
            checked(rep)?,
            checked(self.requested.leaf(&value.requested_limit().encode())?)?,
            checked(&self.role[role])?,
            checked(number(&mut self.source, value.source().coordinate())?)?,
            checked(self.wire.leaf(&wire[..len])?)?,
            checked(self.unit.leaf(&value.source().unit().encode())?)?,
        ])?)
    }
    /// Rebuild every field, including CPE, from the independent runner. Never
    /// execute the program embedded by a supplier.
    pub fn verify(
        &mut self,
        encoded: &[u8],
        runner: &mut PreparedQualifiedQuantityBinary64,
        basis: ProjectionBasis<'_>,
        work: &mut ExactNumericWork,
    ) -> Result<QualifiedQuantityBinary64Target, E> {
        self.verify_record(encoded, None, runner, basis, work)
    }

    /// Bind full replay to the separately obtained original incoming frame.
    pub fn verify_with_incoming(
        &mut self,
        encoded: &[u8],
        incoming: &[u8],
        consumer_limit: RationalQuantity,
        runner: &mut PreparedQualifiedQuantityBinary64,
        basis: ProjectionBasis<'_>,
        work: &mut ExactNumericWork,
    ) -> Result<QualifiedQuantityBinary64Target, E> {
        self.verify_record(
            encoded,
            Some((ExpectedIncoming::Bytes(incoming), consumer_limit)),
            runner,
            basis,
            work,
        )
    }

    pub(crate) fn verify_with_incoming_digest(
        &mut self,
        encoded: &[u8],
        digest: [u8; 32],
        consumer_limit: RationalQuantity,
        runner: &mut PreparedQualifiedQuantityBinary64,
        basis: ProjectionBasis<'_>,
        work: &mut ExactNumericWork,
    ) -> Result<QualifiedQuantityBinary64Target, E> {
        self.verify_record(
            encoded,
            Some((ExpectedIncoming::Digest(digest), consumer_limit)),
            runner,
            basis,
            work,
        )
    }

    fn verify_record(
        &mut self,
        encoded: &[u8],
        consumer: Option<(ExpectedIncoming<'_>, RationalQuantity)>,
        runner: &mut PreparedQualifiedQuantityBinary64,
        basis: ProjectionBasis<'_>,
        work: &mut ExactNumericWork,
    ) -> Result<QualifiedQuantityBinary64Target, E> {
        if encoded.len() > self.maximum_bytes {
            return Err(E::Extent);
        }
        if !encoded.starts_with(&self.schema) {
            return Err(E::Schema);
        }
        let comp = checked(encoded)?
            .record_field("representation")?
            .ok_or(E::Malformed)?
            .variant_payload("binary64_computation")?
            .ok_or(E::Malformed)?;
        let artifact = |name: &str| {
            comp.record_field(name)?
                .ok_or(E::Malformed)?
                .primitive_bytes(BYTES_INFO_ID)
                .map_err(E::from)
        };
        if artifact("program")? != runner.canonical_program() {
            return Err(E::ArtifactMismatch);
        }
        let incoming = artifact("incoming")?;
        if consumer
            .as_ref()
            .is_some_and(|(expected, _)| match expected {
                ExpectedIncoming::Bytes(bytes) => *bytes != incoming,
                ExpectedIncoming::Digest(digest) => *digest != incoming_digest(incoming),
            })
        {
            return Err(E::IncomingMismatch);
        }
        let replay = runner.execute(incoming, work).map_err(E::Computation)?;
        if self.stage(&replay, basis)? != encoded {
            return Err(E::RecordMismatch);
        }
        if let Some((_, limit)) = consumer {
            let source = replay.source();
            if limit.coordinate().is_negative() || limit.role() != source.role() {
                return Err(E::InvalidConsumerLimit);
            }
            let limit = limit
                .convert_to_unit(source.unit(), work)
                .map_err(E::ConsumerArithmetic)?;
            if replay
                .algorithm()
                .error()
                .maximum()
                .checked_compare(limit.coordinate(), work)
                .map_err(RationalQuantityRefusal::Numeric)
                .map_err(E::ConsumerArithmetic)?
                == core::cmp::Ordering::Greater
            {
                return Err(E::InsufficientTolerance);
            }
        }
        Ok(replay.target())
    }
}
