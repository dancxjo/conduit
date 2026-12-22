//! Exhaustive preparation-only induction for small fixed-width state domains.

use super::{decode_program, ArithmeticEvidence, VerifiedArithmeticEvidence};
use crate::{CheckedGear, ExpandedAuthoringPlot, PreparedPortableExpressionEvaluator};
use conduit_core::{
    kind_id, CheckedValueContract, ConnectionTrack, FrontValueLocation, PortTemporal,
    StructuredInfoTypeShape,
};
use core::ops::RangeInclusive;

const MAXIMUM_STATES: u32 = 1024;

#[derive(Debug)]
pub(super) struct RecurrenceFore {
    input: Option<CheckedValueContract>,
    output: Option<CheckedValueContract>,
}

impl RecurrenceFore {
    pub(super) fn for_gear(plot: &ExpandedAuthoringPlot, gear: &CheckedGear) -> Option<Self> {
        let ([input], [output]) = (
            plot.input_bindings.as_slice(),
            plot.output_bindings.as_slice(),
        ) else {
            return None;
        };
        if input.gear_id != gear.gear_id
            || output.gear_id != gear.gear_id
            || input.track != ConnectionTrack::Payload
            || output.track != ConnectionTrack::Payload
        {
            return None;
        }
        Some(Self {
            input: plot
                .front
                .value_contract(&FrontValueLocation::Input(input.front_port_id.clone()))
                .cloned(),
            output: plot
                .front
                .value_contract(&FrontValueLocation::Output(output.front_port_id.clone()))
                .cloned(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiniteRecurrenceEvidence<'a> {
    pub transition: &'a ArithmeticEvidence,
    pub initial: u16,
    pub domain: RangeInclusive<u16>,
    pub checked_states: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiniteRecurrenceRefusal {
    EmptyDomain,
    Capacity,
    InitialOutsideDomain { initial: u16 },
    TransitionContract,
    TransitionRefused { state: u16 },
    SuccessorOutsideDomain { state: u16, successor: u16 },
}

impl VerifiedArithmeticEvidence {
    /// Establish the base and inductive cases for an exact U16 Value transition.
    /// The caller supplies the initial value and complete domain independently
    /// of the source receipt. No evidence here changes scheduler admission.
    pub fn verify_u16_recurrence(
        &self,
        initial: u16,
        domain: RangeInclusive<u16>,
    ) -> Result<FiniteRecurrenceEvidence<'_>, FiniteRecurrenceRefusal> {
        if domain.is_empty() {
            return Err(FiniteRecurrenceRefusal::EmptyDomain);
        }
        let checked_states = u32::from(*domain.end()) - u32::from(*domain.start()) + 1;
        if checked_states > MAXIMUM_STATES {
            return Err(FiniteRecurrenceRefusal::Capacity);
        }
        if !domain.contains(&initial) {
            return Err(FiniteRecurrenceRefusal::InitialOutsideDomain { initial });
        }
        let fore = self
            .recurrence_fore
            .as_ref()
            .ok_or(FiniteRecurrenceRefusal::TransitionContract)?;
        let program =
            decode_program(&self.gear).map_err(|_| FiniteRecurrenceRefusal::TransitionContract)?;
        let u16_kind = kind_id("value/u16");
        for ty in [&program.input_type, &program.output_type] {
            if !matches!(ty.shape(), StructuredInfoTypeShape::Leaf(kind) if kind == &u16_kind) {
                return Err(FiniteRecurrenceRefusal::TransitionContract);
            }
        }
        if self
            .gear
            .inputs
            .iter()
            .chain(&self.gear.outputs)
            .any(|port| port.temporal != PortTemporal::Value)
        {
            return Err(FiniteRecurrenceRefusal::TransitionContract);
        }
        let mut prepared = PreparedPortableExpressionEvaluator::new(&program)
            .map_err(|_| FiniteRecurrenceRefusal::TransitionContract)?;
        for state in domain.clone() {
            let bytes = state.to_le_bytes();
            if fore
                .input
                .as_ref()
                .is_some_and(|contract| contract.validate(&bytes).is_err())
            {
                return Err(FiniteRecurrenceRefusal::TransitionRefused { state });
            }
            let next = prepared
                .evaluate(&bytes)
                .map_err(|_| FiniteRecurrenceRefusal::TransitionRefused { state })?;
            if fore
                .output
                .as_ref()
                .is_some_and(|contract| contract.validate(next).is_err())
            {
                return Err(FiniteRecurrenceRefusal::TransitionRefused { state });
            }
            let next = next
                .try_into()
                .map_err(|_| FiniteRecurrenceRefusal::TransitionContract)?;
            let successor = u16::from_le_bytes(next);
            if !domain.contains(&successor) {
                return Err(FiniteRecurrenceRefusal::SuccessorOutsideDomain { state, successor });
            }
        }
        Ok(FiniteRecurrenceEvidence {
            transition: &self.evidence,
            initial,
            domain,
            checked_states,
        })
    }
}
