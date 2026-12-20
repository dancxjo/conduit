//! Bind the portable selection Fore to the bounded autobiography mechanism.

use conduit_core::StructuredInfoType;
use conduit_plot::rust_binding::NativeRustBinding;

use crate::{
    BoundedAutobiography, ExperienceCandidate, ExperienceKind, MemoryRefusal, RetainedExperience,
};

#[allow(dead_code)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/memory_policy_types.rs"));
}

use generated::{MemoryExperienceKind, MemoryRetentionDecision, MemoryRetentionRequest};

pub(crate) fn retention_request_type() -> Result<StructuredInfoType, MemoryRefusal> {
    MemoryRetentionRequest::semantic_type().map_err(invalid_selection)
}

pub(crate) fn retention_decision_type() -> Result<StructuredInfoType, MemoryRefusal> {
    MemoryRetentionDecision::semantic_type().map_err(invalid_selection)
}

pub const PETE_MEMORY_POLICY_SOURCE: &str =
    include_str!("../../../plots/pete-memory/retention-policy.conduit");

impl ExperienceCandidate {
    /// Project the facts used by the policy without exposing the experience content.
    pub fn retention_policy_input(
        &self,
        input_type: &StructuredInfoType,
    ) -> Result<Vec<u8>, MemoryRefusal> {
        if input_type != &retention_request_type()? {
            return Err(MemoryRefusal::InvalidSelection);
        }
        let kind = match self.kind {
            ExperienceKind::ObservedSign => MemoryExperienceKind::ObservedSign,
            ExperienceKind::HumanStatement => MemoryExperienceKind::HumanStatement,
            ExperienceKind::ModelDerived => MemoryExperienceKind::ModelDerived,
            ExperienceKind::ActionRequest => MemoryExperienceKind::ActionRequest,
            ExperienceKind::EffectResult => MemoryExperienceKind::EffectResult,
            ExperienceKind::BodyBiography => MemoryExperienceKind::BodyBiography,
            ExperienceKind::OperatorCorrection => MemoryExperienceKind::OperatorCorrection,
        };
        MemoryRetentionRequest::new(self.explicit_remember, kind)
            .and_then(NativeRustBinding::encode)
            .map_err(invalid_selection)
    }
}

impl BoundedAutobiography {
    /// Store an admitted decision from the exact planned classification Cord.
    /// Provider availability, write authority, bounds and correction integrity
    /// are checked independently of the policy result.
    pub fn retain_policy_result(
        &mut self,
        candidate: ExperienceCandidate,
        write_authorized: bool,
        decision_type: &StructuredInfoType,
        decision: &[u8],
    ) -> Result<&RetainedExperience, MemoryRefusal> {
        self.retain_with_selection(candidate, write_authorized, || {
            if decision_type != &retention_decision_type()? {
                return Err(MemoryRefusal::InvalidSelection);
            }
            let classification =
                MemoryRetentionDecision::decode(decision).map_err(invalid_selection)?;
            Ok(classification == MemoryRetentionDecision::Selected)
        })
    }
}

fn invalid_selection(_: conduit_plot::rust_binding::NativeBindingRefusal) -> MemoryRefusal {
    MemoryRefusal::InvalidSelection
}
