//! Ordinary checked read-only MCP Mask. Only a selected local provider may
//! complete the renderer effect; no terminal receipt or input Back is reused.
use super::*;
use carrier::{MCP_ACTION_CARRIER, MCP_CARRIER};
use conduit_core::*;
use conduit_face::*;

pub(crate) fn capabilities() -> Vec<CapabilityOffer> {
    let limits = CapabilityLimits {
        max_active_instances: 1,
        max_queue_items: 1,
        max_queue_bytes: MAX_TERMINAL_VALUE_BYTES,
    };
    let implementation = |name: &str| ImplementationOffer {
        execution_profile_id: "std/mcp-resource-mask@1".into(),
        implementation_id: name.into(),
        artifact_id: "std/mcp-resource-mask@1".into(),
    };
    vec![
        face_tee_offer(
            "mcp/tee".into(),
            implementation("conduit.face/tee-kernel@1"),
            limits.clone(),
        ),
        renderer_offer(RendererRealizationOffer {
            capability_id: "mcp/render".into(),
            execution_profile_id: "std/mcp-resource-mask@1".into(),
            implementation_id: "face/renderer-mcp-resource@1".into(),
            artifact_id: "std/mcp-resource-mask@1".into(),
            host_call: HostCallRequirement {
                contract_id: PRESENT_CALL.into(),
                target_kind: Some(kind_id(MCP_CARRIER.renderer_target)),
                maximum_in_flight: 1,
                maximum_input_bytes: MAX_TERMINAL_VALUE_BYTES,
                maximum_output_bytes: MAX_TERMINAL_VALUE_BYTES,
            },
            resource_requirement: resource_requirement("conduit.resource/mcp-output@1", 1),
            limits: limits.clone(),
        }),
        face_interaction_close_offer(
            "mcp/closed-input".into(),
            implementation("face/mcp-input-closed@1"),
            limits,
        ),
    ]
}
pub(crate) fn resources() -> Vec<ResourceOffer> {
    vec![resource_offer(
        "mcp/output",
        "conduit.resource/mcp-output@1",
        1,
    )]
}

pub(crate) fn action_capabilities() -> Vec<CapabilityOffer> {
    let limits = CapabilityLimits {
        max_active_instances: 1,
        max_queue_items: 1,
        max_queue_bytes: MAX_TERMINAL_VALUE_BYTES,
    };
    let profile = "std/mcp-action-mask@1";
    vec![
        face_tee_offer(
            "mcp-action/tee".into(),
            ImplementationOffer {
                execution_profile_id: profile.into(),
                implementation_id: "conduit.face/tee-kernel@1".into(),
                artifact_id: profile.into(),
            },
            limits.clone(),
        ),
        renderer_offer(RendererRealizationOffer {
            capability_id: "mcp-action/render".into(),
            execution_profile_id: profile.into(),
            implementation_id: "face/renderer-mcp-action@1".into(),
            artifact_id: profile.into(),
            host_call: HostCallRequirement {
                contract_id: PRESENT_CALL.into(),
                target_kind: Some(kind_id(MCP_ACTION_CARRIER.renderer_target)),
                maximum_in_flight: 1,
                maximum_input_bytes: MAX_TERMINAL_VALUE_BYTES,
                maximum_output_bytes: MAX_TERMINAL_VALUE_BYTES,
            },
            resource_requirement: resource_requirement("conduit.resource/mcp-action-output@1", 1),
            limits,
        }),
        face_interaction_offer(FaceInteractionRealizationOffer {
            capability_id: "mcp-action/input".into(),
            execution_profile_id: profile.into(),
            implementation_id: "face/mcp-action-input@1".into(),
            artifact_id: profile.into(),
            host_call: HostCallRequirement {
                contract_id: INTERACTION_CALL.into(),
                target_kind: Some(kind_id(FACE_INTERACTION_VALUE_KIND)),
                maximum_in_flight: 1,
                maximum_input_bytes: MAX_TERMINAL_VALUE_BYTES,
                maximum_output_bytes: MAX_FACE_INTERACTION_BYTES as u32,
            },
            resource_requirement: resource_requirement("conduit.resource/mcp-action-input@1", 1),
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 1,
                max_queue_bytes: MAX_FACE_INTERACTION_BYTES as u32 * 8,
            },
        }),
    ]
}
pub(crate) fn action_resources() -> Vec<ResourceOffer> {
    vec![
        resource_offer("mcp-action/input", "conduit.resource/mcp-action-input@1", 1),
        resource_offer(
            "mcp-action/output",
            "conduit.resource/mcp-action-output@1",
            1,
        ),
    ]
}
pub(crate) struct HostedMcpMaskExecution(HostedTerminalMaskExecution);
impl HostedMcpMaskExecution {
    pub(crate) fn new_attached(host: &HostAdvertisement) -> Result<Self, TerminalError> {
        Self::new_selected(host, false)
    }

    pub(crate) fn new_action_attached(host: &HostAdvertisement) -> Result<Self, TerminalError> {
        Self::new_selected(host, true)
    }

    fn new_selected(host: &HostAdvertisement, action: bool) -> Result<Self, TerminalError> {
        let (required, resources, descriptor, source, name) = if action {
            (
                action_capabilities(),
                action_resources(),
                MCP_ACTION_CARRIER,
                include_str!("mcp-action.conduit"),
                "mcp-action",
            )
        } else {
            (
                capabilities(),
                resources(),
                MCP_CARRIER,
                include_str!("mcp.conduit"),
                "mcp",
            )
        };
        carrier::require_attached_offers(host, &required, &resources)
            .map_err(|_| error("current Host lacks exact attached MCP resource provider"))?;
        let mut selected = host.clone();
        selected.capabilities.retain(|offer| {
            !matches!(
                offer.kind_id.as_str(),
                RENDERER_KIND | FACE_INTERACTION_KIND | FACE_TEE_KIND
            ) || required.contains(offer)
        });
        let planned = planning::plan_on_host_source(host, &selected, source, name)?;
        Ok(Self(HostedTerminalMaskExecution::with_plan(
            host, planned, !action, descriptor,
        )?))
    }
    pub(crate) fn planned_mask(&self) -> &PlannedMaskPlot {
        self.0.planned_mask()
    }
    pub(crate) fn begin(
        &mut self,
        host: &HostAdvertisement,
        face: &Face,
    ) -> Result<MaskShow, TerminalError> {
        self.0.validate_current_host(host)?;
        self.0.begin_render(face)
    }
    /// Trusted local provider calls this only after the exact selected fact's
    /// response is successfully written and flushed on its live connection.
    pub(crate) fn complete(
        &mut self,
        host: &HostAdvertisement,
        prepared: &MaskShow,
        bytes: usize,
    ) -> Result<MaskShow, TerminalError> {
        self.0.validate_current_host(host)?;
        self.0.complete_carrier_render(prepared, bytes, 1)
    }
    pub(crate) fn interact(
        &mut self,
        host: &HostAdvertisement,
        interaction: FaceInteraction,
    ) -> Result<MaskInteractionCorrelation, TerminalError> {
        self.0.validate_current_host(host)?;
        self.0.interact(interaction)
    }
}
