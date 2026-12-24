//! Preparation-time composition of declared one-axis distance observations.
//! The declared half-width includes source resolution. Adding a reading to
//! itself is fully correlated, so both the reading and the bound double.
//! No independent-sample or probabilistic interpretation is admitted here.
use crate::{
    tensor_content_digest, CalibrationTransform, CoordinateFrame, MeasurementSample,
    ObservationProvenance, ObservationValue, ScientificObservation, ScientificObservationIdentity,
    TensorAxis, TensorAxisRole, TensorBacking, TensorElement, TensorValue,
};
use conduit_core::{
    semantic_digest, Binary32Rounding, ExactNumericWork, PreparedQuantityBinary32Projection,
    Quantity, QuantityBinary32ProjectionRefusal, QuantityRole, RationalQuantity,
    RationalQuantityRefusal, Unit,
};
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence, NativeRustBinding};

mod wire;
pub use wire::*;

pub const DECLARED_DISTANCE: &str = "data/declared-distance-sample@1";
pub const DOUBLE_DISTANCE: &str = "data/exact-double-distance@1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    UnitOrRole,
    MissingBound,
    NegativeBound,
    Resolution,
    Clock,
    Lineage,
    Payload,
    Calibration,
    Extent,
    NumericalInput(RationalQuantityRefusal),
    Projection(QuantityBinary32ProjectionRefusal),
    ForeignObservation,
    ForeignProjection,
}

/// A canonical inline payload binds the timestamp, physical reading, declared
/// uncertainty and resolution to the existing scientific observation digest.
pub fn distance_payload(
    sample: &MeasurementSample,
    resolution: Quantity,
) -> Result<TensorValue, Refusal> {
    sample.observed_at.validate().map_err(|_| Refusal::Clock)?;
    let bound = sample.uncertainty.ok_or(Refusal::MissingBound)?;
    for q in [sample.value, bound, resolution] {
        if q.unit() != Unit::Meter || q.role() != QuantityRole::Linear {
            return Err(Refusal::UnitOrRole);
        }
    }
    if bound.coefficient() < 0 {
        return Err(Refusal::NegativeBound);
    }
    if resolution.coefficient() <= 0 {
        return Err(Refusal::Resolution);
    }
    // Nearest-step declared acquisition. This is a necessary lower bound,
    // not an assertion that the sensor was physically calibrated.
    if exact_double(bound)?
        .compare(resolution)
        .map_err(|_| Refusal::Resolution)?
        .is_lt()
    {
        return Err(Refusal::Resolution);
    }
    let mut bytes = sample.clone().encode().map_err(|_| Refusal::Payload)?;
    bytes.extend_from_slice(&resolution.encode());
    let tensor = TensorValue {
        element: TensorElement::U8,
        dimensions: BoundedSequence::try_from_iter([bytes.len() as u64])
            .map_err(|_| Refusal::Extent)?,
        axes: BoundedSequence::try_from_iter([TensorAxis {
            role: TensorAxisRole::Feature,
            identity: None,
            unit: None,
        }])
        .map_err(|_| Refusal::Extent)?,
        content_digest: tensor_content_digest(&bytes),
        backing: TensorBacking::Inline(BoundedBytes::new(&bytes).ok_or(Refusal::Extent)?),
    };
    tensor.validate().map_err(|_| Refusal::Payload)?;
    Ok(tensor)
}

#[derive(Clone, Copy)]
pub struct DistanceInput<'a> {
    pub sample: &'a MeasurementSample,
    pub resolution: Quantity,
    pub observation: &'a ScientificObservation,
    pub calibration: &'a CalibrationTransform,
    pub source_frame: &'a CoordinateFrame,
    pub target_frame: &'a CoordinateFrame,
}

fn exact_double(q: Quantity) -> Result<Quantity, Refusal> {
    let coefficient = q.coefficient().checked_mul(2).ok_or(Refusal::Extent)?;
    Quantity::from_decimal(coefficient, q.exponent(), q.unit()).map_err(|_| Refusal::Extent)
}

fn matches_scalar(tensor: &TensorValue, bits: u32) -> bool {
    tensor.element == TensorElement::F32
        && matches!(&tensor.backing, TensorBacking::Inline(bytes) if bytes.as_slice()==bits.to_le_bytes())
}

/// A checked measurement and its derived scientific lineage. The input
/// remains borrowed so callers can inspect the original time and calibration.
pub struct ScaledDistance<'a> {
    input: DistanceInput<'a>,
    sample: MeasurementSample,
    resolution: Quantity,
    derived: ScientificObservation,
}

impl<'a> DistanceInput<'a> {
    pub fn scale_twice(self) -> Result<ScaledDistance<'a>, Refusal> {
        let payload = distance_payload(self.sample, self.resolution)?;
        let obs = self.observation;
        let observation_id = obs.semantic_digest().map_err(|_| Refusal::Lineage)?;
        if obs.clock_identity.as_deref() != Some(self.sample.observed_at.clock_basis().as_str()) {
            return Err(Refusal::Clock);
        }
        let ObservationProvenance::Measured(measured) = &obs.provenance else {
            return Err(Refusal::Lineage);
        };
        if obs.semantic_kind != DECLARED_DISTANCE
            || measured.measurement_profile() != DECLARED_DISTANCE
            || measured.source().content_profile.as_str() != DECLARED_DISTANCE
            || measured.source().identity.digest() != payload.content_digest
            || measured.source().extent.bytes
                != payload.byte_count().map_err(|_| Refusal::Payload)?
            || !matches!(&obs.value,ObservationValue::Tensor(t) if t.value()==&payload)
        {
            return Err(Refusal::Payload);
        }
        let calibration = self.calibration;
        let calibration_id = calibration
            .semantic_digest(self.source_frame, self.target_frame)
            .map_err(|_| Refusal::Calibration)?;
        // The admitted matrix is exactly [2], offset [0]. Reject other
        // transforms instead of silently applying a rounded or unrelated gain.
        if calibration.method_profile != DOUBLE_DISTANCE
            || obs.coordinate_frame.as_ref() != Some(&self.source_frame.identity)
            || self.source_frame.unit != Unit::Meter
            || self.target_frame.unit != Unit::Meter
            || self.source_frame.axes.len() != 1
            || self.target_frame.axes.len() != 1
            || !matches_scalar(&calibration.linear, 0x4000_0000)
            || !matches_scalar(&calibration.translation, 0)
        {
            return Err(Refusal::Calibration);
        }
        let sample = MeasurementSample {
            observed_at: self.sample.observed_at.clone(),
            value: exact_double(self.sample.value)?,
            uncertainty: Some(exact_double(
                self.sample.uncertainty.ok_or(Refusal::MissingBound)?,
            )?),
        };
        let resolution = exact_double(self.resolution)?;
        let result = distance_payload(&sample, resolution)?;
        let mut binding = [0; 96];
        binding[..32].copy_from_slice(&observation_id);
        binding[32..64].copy_from_slice(&calibration_id);
        binding[64..].copy_from_slice(&result.content_digest);
        let source =
            ScientificObservationIdentity::new(obs.identity).map_err(|_| Refusal::Lineage)?;
        let derived = ScientificObservation {
            identity: semantic_digest(DOUBLE_DISTANCE, &binding),
            semantic_kind: DOUBLE_DISTANCE.into(),
            clock_identity: obs.clock_identity.clone(),
            coordinate_frame: Some(self.target_frame.identity.clone()),
            value: ObservationValue::tensor(result).map_err(|_| Refusal::Payload)?,
            provenance: ObservationProvenance::derived(
                DOUBLE_DISTANCE.into(),
                BoundedSequence::try_from_iter([source]).map_err(|_| Refusal::Extent)?,
                calibration.identity.clone(),
            )
            .map_err(|_| Refusal::Lineage)?,
        };
        derived.validate().map_err(|_| Refusal::Lineage)?;
        Ok(ScaledDistance {
            input: self,
            sample,
            resolution,
            derived,
        })
    }
}

impl<'a> ScaledDistance<'a> {
    pub fn input(&self) -> DistanceInput<'a> {
        self.input
    }
    pub fn sample(&self) -> &MeasurementSample {
        &self.sample
    }
    pub fn resolution(&self) -> Quantity {
        self.resolution
    }
    pub fn derived(&self) -> &ScientificObservation {
        &self.derived
    }

    /// Only the nominal coordinate crosses the rounding boundary. The caller
    /// supplies a computational allowance independent of the physical bound.
    pub fn project(
        &self,
        limit: RationalQuantity,
        work: &mut ExactNumericWork,
    ) -> Result<DistanceProjection, Refusal> {
        let numeric = project_nominal(self.sample.value, limit, work)?;
        Ok(DistanceProjection {
            observation: self.derived.identity,
            numeric,
        })
    }

    pub fn verify(
        &self,
        receipt: &DistanceProjection,
        limit: RationalQuantity,
        work: &mut ExactNumericWork,
    ) -> Result<(), Refusal> {
        if receipt.observation != self.derived.identity {
            return Err(Refusal::ForeignObservation);
        }
        // Replay may have a different remaining work envelope. Compare the
        // physical request, exact source and certified result independently.
        let expected = self.project(limit, work)?.numeric;
        let actual = receipt.numeric;
        if expected.source() != actual.source()
            || expected.maximum_error() != actual.maximum_error()
            || expected.target() != actual.target()
            || expected.error() != actual.error()
            || expected.numeric().rounding() != actual.numeric().rounding()
        {
            return Err(Refusal::ForeignProjection);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DistanceProjection {
    observation: [u8; 32],
    numeric: PreparedQuantityBinary32Projection,
}
impl DistanceProjection {
    pub fn observation(&self) -> [u8; 32] {
        self.observation
    }
    pub fn numeric(&self) -> &PreparedQuantityBinary32Projection {
        &self.numeric
    }
}

fn project_nominal(
    reading: Quantity,
    limit: RationalQuantity,
    work: &mut ExactNumericWork,
) -> Result<PreparedQuantityBinary32Projection, Refusal> {
    let nominal =
        RationalQuantity::from_quantity(reading, work).map_err(Refusal::NumericalInput)?;
    let numeric = PreparedQuantityBinary32Projection::prepare(
        nominal,
        Binary32Rounding::NearestTiesEven,
        limit,
        work,
    )
    .map_err(Refusal::Projection)?;
    Ok(numeric)
}
