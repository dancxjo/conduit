//! Single-declaration preparation. The input repeats the three fixed-width
//! coordinates before the canonical Native sample for allocation-free Play.
//! Every byte is compared with the independently admitted scientific input.
use super::*;
use alloc::vec::Vec;
use conduit_core::{
    Binary32ErrorClaim, EXACT_RATIONAL_MAX_ENCODED_BYTES, QUANTITY_ENCODED_LEN as Q,
};

pub const DECLARATION_KIND: &str = "data/declared-distance-frame@1";
pub const PROJECTED_KIND: &str = "data/projected-distance-frame@1";
pub const DECLARATION_MAX: usize = 8192;
pub const PROJECTED_MAX: usize = 16384;
pub const PROJECTION_WORK: u64 = 100_000_000;

pub struct PreparedDistance {
    declaration: Vec<u8>,
    derived: [u8; 32],
    derived_digest: [u8; 32],
    limit: RationalQuantity,
}

fn coordinates(sample: &MeasurementSample, resolution: Quantity) -> Result<[Quantity; 3], Refusal> {
    Ok([
        sample.value,
        sample.uncertainty.ok_or(Refusal::MissingBound)?,
        resolution,
    ])
}

impl PreparedDistance {
    /// Input v1: value, absolute half-width, resolution, numeric limit,
    /// original identity, source digest, calibration digest, Native sample.
    pub fn new(input: DistanceInput<'_>, limit: Quantity) -> Result<Self, Refusal> {
        let scaled = input.scale_twice()?;
        let mut declaration = Vec::with_capacity(DECLARATION_MAX);
        for q in coordinates(input.sample, input.resolution)? {
            declaration.extend_from_slice(&q.encode());
        }
        declaration.extend_from_slice(&limit.encode());
        declaration.extend_from_slice(&input.observation.identity);
        declaration.extend_from_slice(
            &input
                .observation
                .semantic_digest()
                .map_err(|_| Refusal::Lineage)?,
        );
        declaration.extend_from_slice(
            &input
                .calibration
                .semantic_digest(input.source_frame, input.target_frame)
                .map_err(|_| Refusal::Calibration)?,
        );
        let native = input
            .sample
            .clone()
            .encode()
            .map_err(|_| Refusal::Payload)?;
        if native.len() > DECLARATION_MAX - declaration.len() {
            return Err(Refusal::Extent);
        }
        declaration.extend_from_slice(&native);
        let limit =
            RationalQuantity::from_quantity(limit, &mut ExactNumericWork::new(PROJECTION_WORK))
                .map_err(Refusal::NumericalInput)?;
        // Preflight the selected tolerance, but never store a precomputed answer.
        scaled.project(limit, &mut ExactNumericWork::new(PROJECTION_WORK))?;
        Ok(Self {
            declaration,
            derived: scaled.derived.identity,
            derived_digest: scaled
                .derived
                .semantic_digest()
                .map_err(|_| Refusal::Lineage)?,
            limit,
        })
    }
    pub fn declaration(&self) -> &[u8] {
        &self.declaration
    }

    /// Read actual admitted coordinates and project only after exact scaling.
    /// No Native parser, heap growth or provider invocation during Step.
    pub fn execute(&self, input: &[u8], output: &mut [u8]) -> Result<usize, Refusal> {
        if input != self.declaration() {
            return Err(Refusal::ForeignObservation);
        }
        let scale = |index: usize| {
            exact_double(
                Quantity::decode(&input[index * Q..(index + 1) * Q])
                    .map_err(|_| Refusal::Payload)?,
            )
        };
        let values = [scale(0)?, scale(1)?, scale(2)?];
        let receipt = project_nominal(
            values[0],
            self.limit,
            &mut ExactNumericWork::new(PROJECTION_WORK),
        )?;
        self.write(values, receipt, output)
    }

    /// Output v1: length-prefixed original declaration, derived identity and
    /// semantic digest, three scaled coordinates, nearest-even binary32 bits
    /// and the exact rational distance in the nominal Unit (remaining bytes).
    fn write(
        &self,
        values: [Quantity; 3],
        receipt: PreparedQuantityBinary32Projection,
        output: &mut [u8],
    ) -> Result<usize, Refusal> {
        let Binary32ErrorClaim::ExactDistance(distance) = receipt.error() else {
            return Err(Refusal::ForeignProjection);
        };
        let mut error = [0; EXACT_RATIONAL_MAX_ENCODED_BYTES];
        let n = distance.encode(&mut error).map_err(|_| Refusal::Extent)?;
        let total = 4 + self.declaration.len() + 64 + 3 * Q + 4 + n;
        if total > PROJECTED_MAX || total > output.len() {
            return Err(Refusal::Extent);
        }
        let mut at = 0;
        let mut append = |bytes: &[u8]| {
            output[at..at + bytes.len()].copy_from_slice(bytes);
            at += bytes.len();
        };
        append(&(self.declaration.len() as u32).to_le_bytes());
        append(&self.declaration);
        append(&self.derived);
        append(&self.derived_digest);
        for value in values {
            append(&value.encode());
        }
        append(&receipt.target().coordinate().bits().to_le_bytes());
        append(&error[..n]);
        Ok(total)
    }

    /// Consumer-side verification starts from its own declaration, never
    /// from the producer's embedded provenance or numerical tolerance.
    pub fn verify<'a>(
        input: DistanceInput<'a>,
        limit: Quantity,
        delivered: &[u8],
    ) -> Result<(ScaledDistance<'a>, DistanceProjection), Refusal> {
        let expected = Self::new(input, limit)?;
        let scaled = input.scale_twice()?;
        let receipt =
            scaled.project(expected.limit, &mut ExactNumericWork::new(PROJECTION_WORK))?;
        let mut bytes = alloc::vec![0;PROJECTED_MAX];
        let n = expected.write(
            coordinates(scaled.sample(), scaled.resolution())?,
            receipt.numeric,
            &mut bytes,
        )?;
        let prefix = 4 + expected.declaration.len() + 64;
        if delivered.get(..prefix) != Some(&bytes[..prefix]) {
            return Err(Refusal::ForeignObservation);
        }
        if delivered != &bytes[..n] {
            return Err(Refusal::ForeignProjection);
        }
        Ok((scaled, receipt))
    }
}
