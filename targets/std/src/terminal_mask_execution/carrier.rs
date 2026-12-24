//! Closed carrier descriptors for the existing hosted Mask execution boundary.
//! A descriptor is selected by the trusted adapter, never supplied by a Face,
//! a caller's requested target, or a claimed grant. It describes realization;
//! current Host admission and provider liveness remain the owners' responsibility.
use conduit_core::{CapabilityOffer, HostAdvertisement, ResourceOffer};
use conduit_face::ParsecInputInstructionLook;
use conduit_kernel::HostCallId;
use conduit_plan_lowering::lowering::LoweredHostCall;

#[derive(Clone, Copy)]
pub(super) struct CarrierDescriptor {
    pub(super) renderer_target: &'static str,
    pub(super) output_subject: &'static str,
    sign_namespace: &'static str,
    pub(super) instruction_effect: &'static str,
    pub(super) instruction_look: ParsecInputInstructionLook,
}

pub(super) const TERMINAL_CARRIER: CarrierDescriptor = CarrierDescriptor {
    renderer_target: "face/base/std-terminal@1",
    output_subject: "terminal/output",
    sign_namespace: "terminal",
    instruction_effect: super::parsec_instruction_effect::IMPLEMENTATION,
    instruction_look: ParsecInputInstructionLook::Linear,
};

#[cfg(test)]
pub(super) const RASTER_CARRIER: CarrierDescriptor = CarrierDescriptor {
    renderer_target: "face/base/std-raster@1",
    output_subject: "visual/output",
    sign_namespace: "raster",
    instruction_effect: "std/parsec-raster-instruction-effect@1",
    instruction_look: ParsecInputInstructionLook::Arcade,
};

impl CarrierDescriptor {
    pub(super) fn matches_renderer(self, call: &LoweredHostCall) -> bool {
        call.contract_id.as_str() == super::PRESENT_CALL
            && call.target_kind.as_ref().map(|kind| kind.as_str()) == Some(self.renderer_target)
            && call.call == HostCallId(0)
    }

    pub(super) fn prepared_sign(self, sequence: u64) -> String {
        format!("std/{}/prepared/{sequence}", self.sign_namespace)
    }

    pub(super) fn available_sign(self, sequence: u64) -> String {
        format!("std/{}/available/{sequence}", self.sign_namespace)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AttachedOfferRefusal {
    MissingBack,
    MissingResource,
}

/// Require the entire exact offered Back and Resource, not merely its ID,
/// target string or a claimed authority. The selected provider owns this
/// inventory; this comparison does not create an offer or attest liveness.
pub(super) fn require_attached_offers(
    current: &HostAdvertisement,
    capabilities: &[CapabilityOffer],
    resources: &[ResourceOffer],
) -> Result<(), AttachedOfferRefusal> {
    if capabilities
        .iter()
        .any(|offer| !current.capabilities.contains(offer))
    {
        return Err(AttachedOfferRefusal::MissingBack);
    }
    if resources
        .iter()
        .any(|offer| !current.resources.contains(offer))
    {
        return Err(AttachedOfferRefusal::MissingResource);
    }
    Ok(())
}

#[cfg(unix)]
pub(super) const MCP_CARRIER: CarrierDescriptor = CarrierDescriptor {
    renderer_target: "face/base/std-mcp@1",
    output_subject: "mcp/resource",
    sign_namespace: "mcp",
    // The first MCP graph has no instruction Source or effect.
    instruction_effect: "face/mcp-no-instruction-effect@1",
    instruction_look: ParsecInputInstructionLook::Linear,
};

#[cfg(unix)]
pub(super) const MCP_ACTION_CARRIER: CarrierDescriptor = CarrierDescriptor {
    renderer_target: "face/base/std-mcp-action@1",
    output_subject: "mcp/action",
    sign_namespace: "mcp-action",
    instruction_effect: "face/mcp-no-instruction-effect@1",
    instruction_look: ParsecInputInstructionLook::Linear,
};
