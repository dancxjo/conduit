//! Typed Angle admission and exact denotation, separate from numeric realization.
use super::*;
use crate::{
    ExactQuantityConversionRequestRefusal, Quantity, QuantityDimension, QuantityRole, Unit,
};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AngleTrigonometricFunction {
    Sine,
    Cosine,
    Tangent,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AngleTrigonometryRefusal {
    NotAngle,
    UnsupportedRole,
    SourceEvidence(ExactQuantityConversionRequestRefusal),
    Coordinate(RationalQuantityRefusal),
    Denotation(MathematicalValueRefusal),
}
/// Original spelling/Unit, exact coordinate transformation, and mathematical
/// result remain independently inspectable. This is not a machine projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedAngleTrigonometry<'a> {
    function: AngleTrigonometricFunction,
    coordinates: RationalQuantityConversionReceipt<'a>,
    value: MathematicalValue,
}
impl<'a> PreparedAngleTrigonometry<'a> {
    pub fn from_checked(
        function: AngleTrigonometricFunction,
        source: Quantity,
        original: &'a str,
        work: &mut ExactNumericWork,
    ) -> Result<Self, AngleTrigonometryRefusal> {
        use AngleTrigonometryRefusal as R;
        if source.dimension() != QuantityDimension::Angle {
            return Err(R::NotAngle);
        }
        if source.role() != QuantityRole::Linear {
            return Err(R::UnsupportedRole);
        }
        let coordinates = RationalQuantityConversionReceipt::from_checked(
            source,
            Unit::Turn,
            original,
            "turn",
            work,
        )
        .map_err(R::SourceEvidence)?;
        let canonical = coordinates.result().map_err(R::Coordinate)?;
        let mut builder = MathematicalValueBuilder::new();
        let argument = builder
            .insert(MathematicalNode::Rational(canonical.coordinate()), work)
            .map_err(R::Denotation)?;
        let node = match function {
            AngleTrigonometricFunction::Sine => MathematicalNode::SineTurns(argument),
            AngleTrigonometricFunction::Cosine => MathematicalNode::CosineTurns(argument),
            AngleTrigonometricFunction::Tangent => MathematicalNode::TangentTurns(argument),
        };
        let root = builder.insert(node, work).map_err(R::Denotation)?;
        let value = builder.finish(root, work).map_err(R::Denotation)?;
        Ok(Self {
            function,
            coordinates,
            value,
        })
    }
    pub fn function(&self) -> AngleTrigonometricFunction {
        self.function
    }
    pub fn coordinate_projection(&self) -> &RationalQuantityConversionReceipt<'a> {
        &self.coordinates
    }
    pub fn denotation(&self) -> &MathematicalValue {
        &self.value
    }
}

/// Bounded allocation-free writer for a checked runtime Angle. The caller keeps
/// the original Quantity and Source/Unit evidence; only the mathematical result
/// is encoded here. Numerical approximation requires a separate admitted Back.
pub fn encode_angle_trigonometric_denotation(
    function: AngleTrigonometricFunction,
    source: Quantity,
    output: &mut [u8],
    work: &mut ExactNumericWork,
) -> Result<usize, AngleTrigonometryRefusal> {
    use AngleTrigonometryRefusal as R;
    work.charge(1)
        .map_err(|e| R::Denotation(MathematicalValueRefusal::Numeric(e)))?;
    if source.dimension() != QuantityDimension::Angle {
        return Err(R::NotAngle);
    }
    if source.role() != QuantityRole::Linear {
        return Err(R::UnsupportedRole);
    }
    let canonical = RationalQuantity::from_quantity(source, work)
        .and_then(|q| q.convert_to_unit(Unit::Turn, work))
        .map_err(R::Coordinate)?;
    super::symbolic::encode_rational_turns(function, canonical.coordinate(), output, work)
        .map_err(R::Denotation)
}

/// A mathematical Angle may require a symbolic change of coordinates before
/// the exact rational-turn evaluator can consume it. Never round to fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AngleDenotationRefusal {
    Input(crate::QuantityValueContractRefusal),
    UnexpectedUnit,
    Conversion(crate::QuantityCoordinateConversionRefusal),
    Turns(crate::QuantityValueRefusal),
    Denotation(MathematicalValueRefusal),
}

impl crate::PreparedQuantityCoordinateConversion {
    /// Consume the selected Unit's actual Angle frame, retaining the conversion
    /// receipt and canonical turn bytes independently of the result. The caller
    /// supplies separate scratch for turns and publishes only on success.
    pub fn encode_angle_denotation<'a>(
        &mut self,
        function: AngleTrigonometricFunction,
        input: &'a [u8],
        expected_unit: Unit,
        turns: &mut [u8],
        output: &mut [u8],
        work: &mut ExactNumericWork,
    ) -> Result<(crate::QuantityCoordinateConversion<'a>, usize), AngleDenotationRefusal> {
        use AngleDenotationRefusal as R;
        let profile = crate::QuantityValueProfile::Mathematical;
        let angle = profile
            .decode(crate::ANGLE_INFO_ID, input, work)
            .map_err(R::Input)?;
        if angle.unit() != expected_unit {
            return Err(R::UnexpectedUnit);
        }
        let receipt = self
            .execute(input, Unit::Turn, turns, work)
            .map_err(R::Conversion)?;
        let canonical = profile
            .decode(
                crate::ANGLE_INFO_ID,
                &turns[..receipt.encoded_bytes()],
                work,
            )
            .map_err(R::Input)?
            .rational(work)
            .map_err(R::Turns)?;
        let n =
            super::symbolic::encode_rational_turns(function, canonical.coordinate(), output, work)
                .map_err(R::Denotation)?;
        Ok((receipt, n))
    }
}
