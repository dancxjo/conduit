//! Presentation-only coordinates. The original typed property remains authoritative.
use crate::TemperatureDisplayUnit;
use crate::{rounded_quantity_coordinate, QuantityFormatRefusal as Refusal};
use conduit_core::{
    CheckedValueContract, Quantity, QuantityRole, QUANTITY_INFO_ID, TEMPERATURE_INFO_ID,
};
use core::fmt;

/// An absolute temperature converted once and rounded at the requested precision.
/// Only the supported point units can enter this representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TemperatureReading {
    coordinate: i128,
    places: u8,
    unit: TemperatureDisplayUnit,
}

impl TemperatureReading {
    pub fn from_property(
        contract: &CheckedValueContract,
        bytes: &[u8],
        unit: TemperatureDisplayUnit,
        places: u8,
    ) -> Result<Self, Refusal> {
        if !matches!(
            contract.value_kind.as_str(),
            TEMPERATURE_INFO_ID | QUANTITY_INFO_ID
        ) || crate::typed_value::validate(contract, bytes).is_err()
        {
            return Err(Refusal::UnsupportedQuantity);
        }
        let quantity = Quantity::decode(bytes).map_err(|_| Refusal::UnsupportedQuantity)?;
        Self::from_quantity(quantity, unit, places)
    }

    pub(crate) fn from_quantity(
        quantity: Quantity,
        unit: TemperatureDisplayUnit,
        places: u8,
    ) -> Result<Self, Refusal> {
        if quantity.role() != QuantityRole::Point
            || TemperatureDisplayUnit::from_unit(quantity.unit()).is_none()
        {
            return Err(Refusal::UnsupportedQuantity);
        }
        Ok(Self {
            coordinate: rounded_quantity_coordinate(quantity, unit.unit(), places)?,
            places,
            unit,
        })
    }

    pub fn unit(self) -> TemperatureDisplayUnit {
        self.unit
    }
    pub fn decimal_places(self) -> u8 {
        self.places
    }
    /// Signed integer in units of 10^(-decimal_places).
    pub fn coordinate(self) -> i128 {
        self.coordinate
    }

    pub fn symbol(self) -> &'static str {
        match self.unit {
            TemperatureDisplayUnit::Celsius => "°C",
            TemperatureDisplayUnit::Fahrenheit => "°F",
            TemperatureDisplayUnit::Kelvin => "K",
        }
    }
}

impl fmt::Display for TemperatureReading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.coordinate < 0 {
            f.write_str("-")?;
        }
        let magnitude = self.coordinate.unsigned_abs();
        // The shared formatter bounds precision before constructing a reading.
        let scale = 10_u128.pow(u32::from(self.places));
        write!(f, "{}", magnitude / scale)?;
        if self.places != 0 {
            write!(
                f,
                ".{:0width$}",
                magnitude % scale,
                width = usize::from(self.places)
            )?;
        }
        write!(f, " {}", self.symbol())
    }
}
