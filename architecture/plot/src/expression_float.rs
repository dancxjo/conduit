//! Checked finite operations preserve rounding at each selected format width.
//! Encoded equality is handled separately and preserves every IEEE bit class.
macro_rules! finite_operations {
    ($module:ident, $float:ty, $bytes:literal) => {
        pub(crate) mod $module {
            use crate::BinaryOperator;
            use core::cmp::Ordering;
            fn decode(bytes: &[u8]) -> Option<$float> {
                let value = <$float>::from_le_bytes(bytes.try_into().ok()?);
                value.is_finite().then_some(value)
            }
            pub(crate) fn arithmetic(
                operator: BinaryOperator,
                left: &[u8],
                right: &[u8],
            ) -> Option<[u8; $bytes]> {
                let (left, right) = (decode(left)?, decode(right)?);
                let value = match operator {
                    BinaryOperator::Add => left + right,
                    BinaryOperator::Subtract => left - right,
                    BinaryOperator::Multiply => left * right,
                    BinaryOperator::Divide if right != 0. => left / right,
                    BinaryOperator::Remainder if right != 0. => left % right,
                    _ => return None,
                };
                value.is_finite().then(|| value.to_le_bytes())
            }
            pub(crate) fn ordering(left: &[u8], right: &[u8]) -> Option<Ordering> {
                decode(left)?.partial_cmp(&decode(right)?)
            }
        }
    };
}
finite_operations!(binary32, f32, 4);
finite_operations!(binary64, f64, 8);

/// Finite scalar operations used by authored numerical reductions.
#[derive(Clone, Copy)]
pub(crate) enum FiniteFloatCall {
    Widen,
    SquareRoot,
}

impl FiniteFloatCall {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "value/f64" => Some(Self::Widen),
            "math/sqrt-f64" => Some(Self::SquareRoot),
            _ => None,
        }
    }

    pub(crate) fn source_kind(self) -> &'static str {
        match self {
            Self::Widen => conduit_core::F32_INFO_ID,
            Self::SquareRoot => conduit_core::F64_INFO_ID,
        }
    }

    pub(crate) fn evaluate(self, input: &[u8]) -> Option<[u8; 8]> {
        match self {
            Self::Widen => {
                let value = f32::from_le_bytes(input.try_into().ok()?);
                value.is_finite().then(|| f64::from(value).to_le_bytes())
            }
            Self::SquareRoot => {
                let value = f64::from_le_bytes(input.try_into().ok()?);
                (value.is_finite() && value >= 0.0).then(|| libm::sqrt(value).to_le_bytes())
            }
        }
    }
}
