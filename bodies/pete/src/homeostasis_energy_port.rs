//! Project validated observations through the exact checked policy ports.

use conduit_core::{
    StructuredFieldValue, StructuredInfoType, StructuredInfoTypeShape, StructuredInfoValue,
    StructuredInfoValueShape,
};

use crate::{EnergyState, HomeostasisRefusal, HomeostaticState, ValidatedHomeostaticInputs};

impl ValidatedHomeostaticInputs<'_> {
    /// Serialize policy inputs with the Type selected during Plot checking.
    pub fn energy_policy_input(
        &self,
        input_type: &StructuredInfoType,
    ) -> Result<Vec<u8>, HomeostasisRefusal> {
        let (critical, low) = self.energy_policy();
        let StructuredInfoTypeShape::Record { fields, .. } = input_type.shape() else {
            return Err(HomeostasisRefusal::InvalidPolicy);
        };
        let fields = fields
            .iter()
            .map(|field| {
                let kind = field.value_type();
                let value = match field.name() {
                    "reserve" => reserve_value(kind, self.energy_reserve())?,
                    "critical_permille" => integer_value(kind, critical)?,
                    "low_permille" => integer_value(kind, low)?,
                    _ => return Err(HomeostasisRefusal::InvalidPolicy),
                };
                StructuredFieldValue::new(field.name(), value)
                    .map_err(|_| HomeostasisRefusal::InvalidPolicy)
            })
            .collect::<Result<_, _>>()?;
        StructuredInfoValue::record(input_type.clone(), fields)
            .map_err(|_| HomeostasisRefusal::InvalidPolicy)?
            .canonical_bytes()
            .map_err(|_| HomeostasisRefusal::EncodingCapacity)
    }

    /// Assemble a classification delivered through the checked policy output.
    pub fn finish_energy_policy(
        self,
        output_type: &StructuredInfoType,
        bytes: &[u8],
    ) -> Result<HomeostaticState, HomeostasisRefusal> {
        let value = StructuredInfoValue::from_canonical_bytes(bytes)
            .map_err(|_| HomeostasisRefusal::InvalidObservation)?;
        if value.value_type() != output_type {
            return Err(HomeostasisRefusal::InvalidObservation);
        }
        let StructuredInfoValueShape::Variant { tag, .. } = value.shape() else {
            return Err(HomeostasisRefusal::InvalidObservation);
        };
        let energy = match tag {
            "critical" => Some(EnergyState::Critical),
            "low" => Some(EnergyState::Low),
            "nominal" => Some(EnergyState::Nominal),
            "unknown" => None,
            "invalid_profile" => return Err(HomeostasisRefusal::InvalidPolicy),
            _ => return Err(HomeostasisRefusal::InvalidObservation),
        };
        self.finish(energy)
    }
}

fn reserve_value(
    kind: &StructuredInfoType,
    reserve: Option<u16>,
) -> Result<StructuredInfoValue, HomeostasisRefusal> {
    let tag = if reserve.is_some() {
        "measured"
    } else {
        "absent"
    };
    let StructuredInfoTypeShape::Variant { cases, .. } = kind.shape() else {
        return Err(HomeostasisRefusal::InvalidPolicy);
    };
    let case = cases
        .iter()
        .find(|case| case.tag() == tag)
        .ok_or(HomeostasisRefusal::InvalidPolicy)?;
    let payload_type = case.payload_type();
    let payload = match reserve {
        Some(value) => integer_value(payload_type, value)?,
        None => StructuredInfoValue::leaf(payload_type.clone(), Vec::new())
            .map_err(|_| HomeostasisRefusal::InvalidPolicy)?,
    };
    StructuredInfoValue::variant(kind.clone(), tag, payload)
        .map_err(|_| HomeostasisRefusal::InvalidPolicy)
}

fn integer_value(
    kind: &StructuredInfoType,
    value: u16,
) -> Result<StructuredInfoValue, HomeostasisRefusal> {
    StructuredInfoValue::leaf(kind.clone(), i32::from(value).to_le_bytes().to_vec())
        .map_err(|_| HomeostasisRefusal::InvalidPolicy)
}
