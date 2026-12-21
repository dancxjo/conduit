//! Project validated observations through the exact checked policy ports.

use conduit_core::StructuredInfoType;
use conduit_plot::rust_binding::NativeRustBinding;

use crate::{EnergyState, HomeostasisRefusal, HomeostaticState, ValidatedHomeostaticInputs};

#[allow(dead_code)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/energy_policy_types.rs"));
}

use generated::{EnergyClassification, EnergyReserve, EnergyThresholds};

pub(crate) fn energy_request_type() -> Result<StructuredInfoType, HomeostasisRefusal> {
    EnergyThresholds::semantic_type().map_err(|_| HomeostasisRefusal::InvalidPolicy)
}

pub(crate) fn encode_energy_request(
    reserve: Option<u16>,
    critical: u16,
    low: u16,
) -> Result<Vec<u8>, HomeostasisRefusal> {
    let reserve = match reserve {
        Some(value) => EnergyReserve::Measured(i32::from(value)),
        None => EnergyReserve::Absent,
    };
    EnergyThresholds::new(i32::from(critical), i32::from(low), reserve)
        .map_err(|_| HomeostasisRefusal::InvalidPolicy)?
        .encode()
        .map_err(|_| HomeostasisRefusal::EncodingCapacity)
}

pub(crate) fn energy_result_type() -> Result<StructuredInfoType, HomeostasisRefusal> {
    EnergyClassification::semantic_type().map_err(|_| HomeostasisRefusal::InvalidPolicy)
}

impl ValidatedHomeostaticInputs<'_> {
    /// Serialize policy inputs with the Type selected during Plot checking.
    pub fn energy_policy_input(
        &self,
        input_type: &StructuredInfoType,
    ) -> Result<Vec<u8>, HomeostasisRefusal> {
        let expected = energy_request_type()?;
        if input_type != &expected {
            return Err(HomeostasisRefusal::InvalidPolicy);
        }
        let (critical, low) = self.energy_policy();
        encode_energy_request(self.energy_reserve(), critical, low)
    }

    /// Assemble a classification delivered through the checked policy output.
    pub fn finish_energy_policy(
        self,
        output_type: &StructuredInfoType,
        bytes: &[u8],
    ) -> Result<HomeostaticState, HomeostasisRefusal> {
        let expected = energy_result_type()?;
        if output_type != &expected {
            return Err(HomeostasisRefusal::InvalidPolicy);
        }
        let result = EnergyClassification::decode(bytes)
            .map_err(|_| HomeostasisRefusal::InvalidObservation)?;
        let energy = match result {
            EnergyClassification::Critical => Some(EnergyState::Critical),
            EnergyClassification::Low => Some(EnergyState::Low),
            EnergyClassification::Nominal => Some(EnergyState::Nominal),
            EnergyClassification::Unknown => None,
            EnergyClassification::InvalidProfile => return Err(HomeostasisRefusal::InvalidPolicy),
        };
        self.finish(energy)
    }
}
