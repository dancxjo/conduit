//! Held @4 and @5 inline reports. Never widen the installed @1 reader.
//! The caller pins the checked definition at preparation. A computation
//! requires a separate source-bound verifier even when structurally valid.
use super::*;

pub const REPORTED_NEAR_MAX_BYTES: usize = 131_072;
pub struct PreparedReportedNearVerifier {
    schema: Vec<u8>,
}
impl PreparedReportedNearVerifier {
    /// Definition admission only. A valid schema is never a value witness.
    pub fn supports_computation(schema: &StructuredInfoType) -> bool {
        schema::reported_schema(schema) && schema::has_computation(schema)
    }
    pub fn new(schema: &StructuredInfoType) -> Result<Self, Refusal> {
        if !schema::reported_schema(schema) {
            return Err(Refusal::Schema);
        }
        Ok(Self {
            schema: schema.canonical_bytes().map_err(|_| Refusal::Schema)?,
        })
    }
    pub fn verify(
        &self,
        encoded: &[u8],
        quantity_kind: &str,
        consumer_limit: RationalQuantity,
        expected_source_wire_digest: Option<[u8; 32]>,
        work: &mut ExactNumericWork,
    ) -> Result<VerifiedNearQuantity, Refusal> {
        if encoded.len() > REPORTED_NEAR_MAX_BYTES {
            return Err(Refusal::Extent);
        }
        work.charge(REPORTED_VALIDATION_WORK)
            .map_err(numeric_error)?;
        let value = validate_pinned_frame(&self.schema, encoded)?;
        Self::verify_validated(
            value,
            quantity_kind,
            consumer_limit,
            expected_source_wire_digest,
            work,
        )
    }
    pub(super) fn verify_validated(
        value: Value<'_>,
        quantity_kind: &str,
        consumer_limit: RationalQuantity,
        expected_source_wire_digest: Option<[u8; 32]>,
        work: &mut ExactNumericWork,
    ) -> Result<VerifiedNearQuantity, Refusal> {
        let result = PreparedNearQuantityVerifier::verify_validated(
            value,
            quantity_kind,
            consumer_limit,
            expected_source_wire_digest,
            work,
        )?;
        let requested = RationalQuantity::from_quantity(result.requested_limit(), work)
            .map_err(rational_error)?;
        rational_report::verify(
            value,
            result.source(),
            result.requested_limit(),
            requested,
            result.representation(),
            work,
        )?;
        Ok(result)
    }
}
// Inline replay also walks source-wire, evidence and maximum-error.
pub(super) const REPORTED_VALIDATION_WORK: u64 =
    MATHEMATICAL_NEAR_VALIDATION_WORK + 12 * crate::MATHEMATICAL_VALUE_VALIDATION_WORK;
