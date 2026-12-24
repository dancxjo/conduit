//! The ordinary semantic Mask graph, specialized to attached hosted terminal I/O.
use super::*;
use conduit_core::*;
use conduit_face::*;
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    KindSignature, ProfileCatalog, StartupCatalog,
};
use std::collections::BTreeMap;

pub(super) fn plan(host: &HostAdvertisement) -> Result<PlannedMaskPlot, TerminalError> {
    let mut attached = host.clone();
    attached.bases.clear();
    attached.resources = terminal_resources();
    attached.capabilities = terminal_capabilities();
    attached.planner_capabilities.clear();
    plan_on_host(host, &attached)
}

/// The attached path must plan against the actual current Host advertisement.
/// Merely copying its Host/Boot into a made-up terminal offer is insufficient.
pub(super) fn plan_attached(host: &HostAdvertisement) -> Result<PlannedMaskPlot, TerminalError> {
    validate_attached_host(host)?;
    plan_on_host(host, host)
}

pub(crate) fn plan_attached_parsec(
    host: &HostAdvertisement,
) -> Result<PlannedMaskPlot, TerminalError> {
    validate_attached_host(host)?;
    plan_on_host_source(
        host,
        host,
        include_str!("parsec_terminal.conduit"),
        "parsec/terminal-mask",
    )
}

fn validate_attached_host(host: &HostAdvertisement) -> Result<(), TerminalError> {
    carrier::require_attached_offers(
        host,
        &attached_terminal_capabilities(),
        &attached_terminal_resources(),
    )
    .map_err(|refusal| match refusal {
        carrier::AttachedOfferRefusal::MissingBack => {
            error("current Host does not offer the attached terminal Back")
        }
        carrier::AttachedOfferRefusal::MissingResource => {
            error("current Host does not offer the attached terminal resource")
        }
    })
}

fn plan_on_host(
    host: &HostAdvertisement,
    planning_host: &HostAdvertisement,
) -> Result<PlannedMaskPlot, TerminalError> {
    plan_on_host_source(
        host,
        planning_host,
        include_str!("terminal.conduit"),
        "terminal",
    )
}

pub(super) fn plan_on_host_source(
    host: &HostAdvertisement,
    planning_host: &HostAdvertisement,
    source: &str,
    name: &str,
) -> Result<PlannedMaskPlot, TerminalError> {
    if host.protocol_version != PROTOCOL_VERSION
        || host.host_id.as_str().is_empty()
        || host.boot_id.as_str().is_empty()
        || host.offer_generation.0 == 0
    {
        return Err(error("invalid current Host/Boot/generation"));
    }
    let mut startup = StartupCatalog::new();
    let mut catalog = ProfileCatalog::new();
    install_mask_plot_value_aliases(&mut startup).map_err(error)?;
    for kind in [
        face_tee_kind_projection(),
        renderer_kind_projection(),
        face_interaction_kind_projection(),
    ] {
        startup
            .insert(KindSignature {
                kind: kind.kind_id.as_str().into(),
                startup_parameters: vec![conduit_plot::StartupParameterSignature {
                    name: "label".into(),
                    value_type: "Text".into(),
                    default: None,
                }],
            })
            .map_err(debug_error)?;
        catalog.insert(kind).map_err(debug_error)?;
    }
    if name.starts_with("parsec/") {
        crate::flow_activation::parsec_instruction_source_offer::install_catalogs(
            &mut startup,
            &mut catalog,
        )
        .map_err(error)?;
        super::parsec_instruction_effect::install_catalogs(&mut startup, &mut catalog)
            .map_err(error)?;
    }
    let checked =
        check_syntax_document(&parse_syntax_document(source), &startup).map_err(debug_error)?;
    let authoring =
        expand_canonical_plot_for_authoring(&checked, name, &catalog).map_err(debug_error)?;
    let mask = MaskPlot::admit(&authoring).map_err(debug_error)?;
    let hosts = [planning_host.clone()];
    let placements =
        default_expanded_placements(&authoring.expanded, &hosts).map_err(debug_error)?;
    let boundaries = [
        (PortDirection::Input, "face"),
        (PortDirection::Output, "show"),
        (PortDirection::Output, "interaction"),
    ]
    .into_iter()
    .map(|(direction, name)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: port_id(name),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: if name == "interaction" {
                    MAX_FACE_INTERACTION_BYTES as u32
                } else {
                    MAX_TERMINAL_VALUE_BYTES
                },
            },
        )
    })
    .collect();
    let plan = plan_expanded_authoring_with_options(
        &authoring,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: MAX_TERMINAL_VALUE_BYTES,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .map_err(debug_error)?;
    PlannedMaskPlot::admit(&mask, &plan).map_err(debug_error)
}

pub(crate) fn terminal_capabilities() -> Vec<CapabilityOffer> {
    attached_terminal_capabilities()
}

pub(crate) const READ_ONLY_INTERACTION_IMPLEMENTATION: &str = "face/terminal-input-closed@1";

pub(super) fn is_closed_interaction(implementation: &str) -> bool {
    implementation == READ_ONLY_INTERACTION_IMPLEMENTATION
        || implementation == "face/mcp-input-closed@1"
}

pub(crate) fn attached_terminal_capabilities() -> Vec<CapabilityOffer> {
    let limits = CapabilityLimits {
        max_active_instances: 1,
        max_queue_items: 1,
        max_queue_bytes: MAX_TERMINAL_VALUE_BYTES,
    };
    vec![
        face_tee_offer(
            "terminal/tee".into(),
            ImplementationOffer {
                execution_profile_id: "std/terminal-mask@1".into(),
                implementation_id: "conduit.face/tee-kernel@1".into(),
                artifact_id: "std/terminal-mask@1".into(),
            },
            limits.clone(),
        ),
        renderer_offer(RendererRealizationOffer {
            capability_id: "terminal/render".into(),
            execution_profile_id: "std/terminal-mask@1".into(),
            implementation_id: "face/renderer-terminal@1".into(),
            artifact_id: "std/terminal-mask@1".into(),
            host_call: HostCallRequirement {
                contract_id: PRESENT_CALL.into(),
                target_kind: Some(kind_id(TERMINAL_CARRIER.renderer_target)),
                maximum_in_flight: 1,
                maximum_input_bytes: MAX_TERMINAL_VALUE_BYTES,
                maximum_output_bytes: MAX_TERMINAL_VALUE_BYTES,
            },
            resource_requirement: resource_requirement("conduit.resource/terminal-output@1", 1),
            limits: limits.clone(),
        }),
        face_interaction_offer(FaceInteractionRealizationOffer {
            capability_id: "terminal/input".into(),
            execution_profile_id: "std/terminal-mask@1".into(),
            implementation_id: "face/terminal-input@1".into(),
            artifact_id: "std/terminal-mask@1".into(),
            host_call: HostCallRequirement {
                contract_id: INTERACTION_CALL.into(),
                target_kind: Some(kind_id(FACE_INTERACTION_VALUE_KIND)),
                maximum_in_flight: 1,
                maximum_input_bytes: MAX_TERMINAL_VALUE_BYTES,
                maximum_output_bytes: MAX_FACE_INTERACTION_BYTES as u32,
            },
            resource_requirement: resource_requirement("conduit.resource/terminal-input@1", 1),
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 1,
                max_queue_bytes: MAX_FACE_INTERACTION_BYTES as u32 * 8,
            },
        }),
    ]
}

pub(crate) fn terminal_resources() -> Vec<ResourceOffer> {
    vec![
        resource_offer("terminal/input", "conduit.resource/terminal-input@1", 1),
        resource_offer("terminal/output", "conduit.resource/terminal-output@1", 1),
    ]
}

pub(crate) fn attached_terminal_resources() -> Vec<ResourceOffer> {
    terminal_resources()
}

/// Extra exact offers for the internal Parsec instruction encounter.
/// These retain the existing single terminal-output reservation.
pub(crate) fn parsec_instruction_capabilities() -> Result<Vec<CapabilityOffer>, String> {
    Ok(vec![
        crate::flow_activation::parsec_instruction_source_offer::offer()?,
        super::parsec_instruction_effect::offer()?,
        crate::flow_activation::required_parsec_input_instruction_offer()?,
    ])
}

/// Actual attached-provider supplementary operation reservation.
pub(crate) fn parsec_instruction_resources() -> Vec<ResourceOffer> {
    vec![super::parsec_instruction_effect::resource()]
}

#[cfg(test)]
mod parsec_instruction_tests {
    use super::*;
    #[test]
    fn parsec_instruction_stays_internal_to_canonical_mask_front() {
        let mut host = crate::StdHost::new_with_config(crate::StdHostConfig {
            host_id: "proof/parsec-internal-instruction".into(),
            boot_id: "proof/parsec-internal-instruction/boot".into(),
            offer_generation: OfferGeneration(1),
        })
        .advertisement()
        .clone();
        host.capabilities.extend(attached_terminal_capabilities());
        host.capabilities
            .push(crate::flow_activation::parsec_instruction_source_offer::offer().unwrap());
        host.capabilities
            .push(super::super::parsec_instruction_effect::offer().unwrap());
        host.resources.extend(attached_terminal_resources());
        host.resources
            .push(super::super::parsec_instruction_effect::resource());
        host.capabilities
            .sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
        host.resources.sort_by(|a, b| a.pool_id.cmp(&b.pool_id));
        let planned = plan_attached_parsec(&host).unwrap();
        assert_eq!(planned.plan.fragments.len(), 1);
        let fragment = &planned.plan.fragments[0];
        assert_eq!(fragment.placements.len(), 5);
        let lowered = lower_plan_fragment(fragment).unwrap();
        assert_eq!(lowered.cords.len(), 8);
        assert_eq!(lowered.host_calls.len(), 4);
        assert!(matches!(
            super::super::kernel::prepare(fragment, &lowered).unwrap(),
            super::super::kernel::Scheduler::Parsec(_)
        ));
        assert_eq!(
            lowered
                .fore_ports
                .iter()
                .filter(|p| p.direction == PortDirection::Input)
                .count(),
            1
        );
        assert_eq!(
            lowered
                .fore_ports
                .iter()
                .filter(|p| p.direction == PortDirection::Output)
                .count(),
            2
        );
    }
}
