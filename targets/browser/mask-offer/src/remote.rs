//! Browser Face and Show Fores selected on current owner carrier offers.
//!
//! The interaction return remains the existing provisional route until its
//! finite sharing of the one-item return Line is planned and executable.

use conduit_core::{
    BaseImplementationId, ConnectionTrack, HostAdvertisement, LineOffer, PortDirection,
};
use conduit_face::{PlannedMaskPlot, MAX_OWNER_FACE_RESPONSE_BYTES};
use conduit_planner::{bind_external_fore_lines, ExternalForeLineChoice};

use crate::{planned_mask_with_fore_limits, OwnerCarrierForeLimits};

const WEBSOCKET: &conduit_host_browser_make::BrowserLineRealizationDescriptor =
    &conduit_host_browser_make::BROWSER_LINE_REALIZATIONS[0];

/// Seal the browser Mask's Face input and Show output on exact carrier Lines.
/// The one-item Fore budgets are no larger than the admitted directional
/// payloads; the whole Face response is also bounded at 60 KiB by its route.
pub fn planned_owner_face_show_mask(
    browser: &HostAdvertisement,
    owner: &HostAdvertisement,
    face_line: &LineOffer,
    return_line: &LineOffer,
    source: &str,
    name: &str,
) -> Result<PlannedMaskPlot, String> {
    planned_owner_mask(browser, owner, face_line, return_line, None, source, name)
}

/// Select a distinct, carrier-backed interaction return as well as Face and Show.
pub fn planned_owner_face_show_interaction_mask(
    browser: &HostAdvertisement,
    owner: &HostAdvertisement,
    face_line: &LineOffer,
    return_line: &LineOffer,
    interaction_line: &LineOffer,
    source: &str,
    name: &str,
) -> Result<PlannedMaskPlot, String> {
    planned_owner_mask(
        browser,
        owner,
        face_line,
        return_line,
        Some(interaction_line),
        source,
        name,
    )
}

fn planned_owner_mask(
    browser: &HostAdvertisement,
    owner: &HostAdvertisement,
    face_line: &LineOffer,
    return_line: &LineOffer,
    interaction_line: Option<&LineOffer>,
    source: &str,
    name: &str,
) -> Result<PlannedMaskPlot, String> {
    let full = source == crate::MASK_SOURCE
        && browser.capabilities.contains(&crate::full_profile::offer())
        && browser
            .capabilities
            .iter()
            .filter(|c| c.kind_id == crate::kind().kind_id)
            .count()
            == 1;
    // A Face can require the standard Mask after the owner has admitted a
    // full carrier. Keep the carrier and Mask preparation limits independent.
    let full_line = &conduit_host_browser_make::OWNER_FACE_FULL_LINE;
    let face_limits = face_line.binding.limits;
    let has_full_carrier = face_limits.maximum_in_flight_items == full_line.maximum_in_flight_items
        && face_limits.maximum_payload_bytes == full_line.maximum_payload_bytes
        && face_limits.maximum_frame_bytes == full_line.maximum_frame_bytes
        && face_limits.maximum_buffered_bytes == full_line.maximum_buffered_bytes;
    let websocket = if full || has_full_carrier {
        full_line
    } else {
        WEBSOCKET
    };
    for line in [Some(face_line), Some(return_line), interaction_line]
        .into_iter()
        .flatten()
    {
        let limits = line.binding.limits;
        if line.binding.base.as_str() != websocket.base_implementation_id
            || line.contract != websocket.contract
            || limits.maximum_in_flight_items > websocket.maximum_in_flight_items
            || limits.maximum_payload_bytes > websocket.maximum_payload_bytes
            || limits.maximum_frame_bytes > websocket.maximum_frame_bytes
            || limits.maximum_buffered_bytes > websocket.maximum_buffered_bytes
        {
            return Err("browser Mask Line is outside the reviewed WebSocket offer".into());
        }
    }
    let face_bytes = face_line.binding.limits.maximum_payload_bytes.min(if full {
        conduit_host_browser_make::OWNER_FACE_FULL_MAXIMUM_FACE_BYTES
    } else {
        MAX_OWNER_FACE_RESPONSE_BYTES as u32
    });
    let show_bytes = return_line
        .binding
        .limits
        .maximum_payload_bytes
        .min(MAX_OWNER_FACE_RESPONSE_BYTES as u32);
    let planned = planned_mask_with_fore_limits(
        browser,
        source,
        name,
        Some(OwnerCarrierForeLimits {
            face_bytes,
            show_bytes,
        }),
    )?;
    let mut choices = vec![
        ExternalForeLineChoice {
            host_id: browser.host_id.clone(),
            boot_id: browser.boot_id.clone(),
            direction: PortDirection::Input,
            front_port_id: planned.mask.face_input.front_port_id.clone(),
            track: ConnectionTrack::Payload,
            peer_host_id: owner.host_id.clone(),
            peer_boot_id: owner.boot_id.clone(),
            line_id: face_line.line_id.clone(),
        },
        ExternalForeLineChoice {
            host_id: browser.host_id.clone(),
            boot_id: browser.boot_id.clone(),
            direction: PortDirection::Output,
            front_port_id: planned.mask.show_output.front_port_id.clone(),
            track: ConnectionTrack::Payload,
            peer_host_id: owner.host_id.clone(),
            peer_boot_id: owner.boot_id.clone(),
            line_id: return_line.line_id.clone(),
        },
    ];
    if let Some(interaction_line) = interaction_line {
        choices.push(ExternalForeLineChoice {
            host_id: browser.host_id.clone(),
            boot_id: browser.boot_id.clone(),
            direction: PortDirection::Output,
            front_port_id: planned.mask.interaction_output.front_port_id.clone(),
            track: ConnectionTrack::Payload,
            peer_host_id: owner.host_id.clone(),
            peer_boot_id: owner.boot_id.clone(),
            line_id: interaction_line.line_id.clone(),
        });
    }
    let offers = [Some(face_line), Some(return_line), interaction_line]
        .into_iter()
        .flatten()
        .cloned()
        .collect::<Vec<_>>();
    let plan = bind_external_fore_lines(
        &planned.plan,
        &choices,
        &offers,
        &[BaseImplementationId::from(WEBSOCKET.base_implementation_id)],
    )
    .map_err(|error| format!("browser Mask Fore Line refused: {error}"))?;
    PlannedMaskPlot::admit(&planned.mask, &plan).map_err(|error| format!("{error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{
        process_owned_line_offer_with_limits, resource_offer, BootId, HostId, HostProfileId,
        LineAvailability, LinkLimits, OfferGeneration, FACE_RESOURCE_CLASS, PROTOCOL_VERSION,
    };

    fn host(id: &str, browser: bool) -> HostAdvertisement {
        HostAdvertisement {
            declared_name: None,
            protocol_version: PROTOCOL_VERSION,
            host_id: HostId::from(id),
            boot_id: BootId::from(format!("{id}/boot")),
            offer_generation: OfferGeneration(1),
            profile: HostProfileId::from(if browser { "browser" } else { "hosted" }),
            bases: vec![],
            resources: if browser {
                vec![resource_offer("browser/face", FACE_RESOURCE_CLASS, 1)]
            } else {
                vec![]
            },
            planner_capabilities: vec![],
            capabilities: if browser {
                vec![crate::offer()]
            } else {
                vec![]
            },
        }
    }

    fn lines(owner: &HostAdvertisement, browser: &HostAdvertisement) -> [LineOffer; 3] {
        let limits = LinkLimits {
            maximum_in_flight_items: 1,
            maximum_payload_bytes: 64 * 1024,
            maximum_buffered_bytes: 256 * 1024,
            maximum_frame_bytes: 64 * 1024,
        };
        let mut face = process_owned_line_offer_with_limits(
            "face-line",
            "face-binding",
            BaseImplementationId::from("conduit.base/websocket-rfc6455@1"),
            "websocket-instance",
            owner,
            browser,
            limits,
        );
        let mut returning = process_owned_line_offer_with_limits(
            "return-line",
            "return-binding",
            BaseImplementationId::from("conduit.base/websocket-rfc6455@1"),
            "websocket-instance",
            browser,
            owner,
            limits,
        );
        let mut interaction = process_owned_line_offer_with_limits(
            "interaction-line",
            "interaction-binding",
            BaseImplementationId::from("conduit.base/websocket-rfc6455@1"),
            "websocket-instance",
            browser,
            owner,
            limits,
        );
        face.contract = WEBSOCKET.contract;
        returning.contract = WEBSOCKET.contract;
        interaction.contract = WEBSOCKET.contract;
        [face, returning, interaction]
    }

    #[test]
    fn current_lines_select_only_face_and_show_without_changing_the_local_mask() {
        let owner = host("owner", false);
        let browser = host("browser", true);
        let [face, returning, _] = lines(&owner, &browser);
        let selected = planned_owner_face_show_mask(
            &browser,
            &owner,
            &face,
            &returning,
            crate::MASK_SOURCE,
            "browser-graphical",
        )
        .unwrap();
        let local = crate::planned_mask(&browser, crate::MASK_SOURCE, "browser-graphical").unwrap();
        assert_ne!(selected.plan.plan_id, local.plan.plan_id);
        let fores = &selected.plan.fragments[0].fore_ports;
        let fore = |name| {
            fores
                .iter()
                .find(|fore| fore.front_port_id.as_str() == name)
                .unwrap()
        };
        assert_eq!(fore("face").selected_line, Some(face.admitted_line()));
        assert_eq!(fore("show").selected_line, Some(returning.admitted_line()));
        assert_eq!(fore("interaction").selected_line, None);
        assert_eq!(fore("face").item_capacity, 1);
        assert_eq!(fore("show").item_capacity, 1);
        assert_eq!(
            fore("face").byte_capacity,
            MAX_OWNER_FACE_RESPONSE_BYTES as u32
        );
        assert_eq!(
            fore("show").byte_capacity,
            MAX_OWNER_FACE_RESPONSE_BYTES as u32
        );
        assert_eq!(
            fore("interaction").byte_capacity,
            conduit_face::MAX_FACE_INTERACTION_BYTES as u32
        );
        assert_eq!(
            local.plan.fragments[0].fore_ports[0].byte_capacity,
            crate::MASK_BYTES
        );
        assert!(conduit_core::verify_plan(&selected.plan));
    }

    #[test]
    fn stale_or_unavailable_carrier_offer_refuses_and_smaller_line_reduces_fore_bound() {
        let owner = host("owner", false);
        let browser = host("browser", true);
        let [face, returning, _] = lines(&owner, &browser);
        let mut stale = face.clone();
        stale.binding.sink.boot_id = BootId::from("stale");
        assert!(planned_owner_face_show_mask(
            &browser,
            &owner,
            &stale,
            &returning,
            crate::MASK_SOURCE,
            "browser-graphical"
        )
        .is_err());
        let mut unavailable = returning.clone();
        unavailable.availability.availability = LineAvailability::Unavailable;
        assert!(planned_owner_face_show_mask(
            &browser,
            &owner,
            &face,
            &unavailable,
            crate::MASK_SOURCE,
            "browser-graphical"
        )
        .is_err());
        let mut wrong_base = returning.clone();
        wrong_base.binding.base = BaseImplementationId::from("conduit.base/unreviewed@1");
        assert!(planned_owner_face_show_mask(
            &browser,
            &owner,
            &face,
            &wrong_base,
            crate::MASK_SOURCE,
            "browser-graphical"
        )
        .is_err());
        let mut smaller = face;
        smaller.binding.limits.maximum_payload_bytes = 8 * 1024;
        let planned = planned_owner_face_show_mask(
            &browser,
            &owner,
            &smaller,
            &returning,
            crate::MASK_SOURCE,
            "browser-graphical",
        )
        .unwrap();
        let face_fore = planned.plan.fragments[0]
            .fore_ports
            .iter()
            .find(|fore| fore.front_port_id.as_str() == "face")
            .unwrap();
        assert_eq!(face_fore.byte_capacity, 8 * 1024);
    }

    #[test]
    fn standard_mask_keeps_its_fore_bound_on_the_full_carrier() {
        let owner = host("owner", false);
        let browser = host("browser", true);
        let [mut face, mut returning, mut interaction] = lines(&owner, &browser);
        let descriptor = &conduit_host_browser_make::OWNER_FACE_FULL_LINE;
        for line in [&mut face, &mut returning, &mut interaction] {
            line.binding.limits = LinkLimits {
                maximum_in_flight_items: descriptor.maximum_in_flight_items,
                maximum_payload_bytes: descriptor.maximum_payload_bytes,
                maximum_buffered_bytes: descriptor.maximum_buffered_bytes,
                maximum_frame_bytes: descriptor.maximum_frame_bytes,
            };
        }
        let plan = |interaction: &LineOffer| {
            planned_owner_face_show_interaction_mask(
                &browser,
                &owner,
                &face,
                &returning,
                interaction,
                crate::MASK_SOURCE,
                "browser-graphical",
            )
        };
        let selected = plan(&interaction).unwrap();
        assert!(!crate::full_profile::selected(&selected));
        let fore = selected.plan.fragments[0]
            .fore_ports
            .iter()
            .find(|fore| fore.front_port_id.as_str() == "face")
            .unwrap();
        assert_eq!(fore.byte_capacity, MAX_OWNER_FACE_RESPONSE_BYTES as u32);
        assert_eq!(fore.selected_line, Some(face.admitted_line()));

        interaction.binding.limits.maximum_buffered_bytes += 1;
        assert!(plan(&interaction).is_err());
    }

    #[test]
    fn interaction_requires_its_own_current_carrier_line() {
        let owner = host("owner", false);
        let browser = host("browser", true);
        let [face, returning, interaction] = lines(&owner, &browser);
        let selected = planned_owner_face_show_interaction_mask(
            &browser,
            &owner,
            &face,
            &returning,
            &interaction,
            crate::MASK_SOURCE,
            "browser-graphical",
        )
        .unwrap();
        let fores = &selected.plan.fragments[0].fore_ports;
        assert_eq!(
            fores
                .iter()
                .find(|fore| fore.front_port_id.as_str() == "interaction")
                .unwrap()
                .selected_line,
            Some(interaction.admitted_line())
        );
        assert!(conduit_core::verify_plan(&selected.plan));
        assert!(planned_owner_face_show_interaction_mask(
            &browser,
            &owner,
            &face,
            &returning,
            &returning,
            crate::MASK_SOURCE,
            "browser-graphical",
        )
        .is_err());
        let mut stale = interaction;
        stale.availability.availability = LineAvailability::Unavailable;
        assert!(planned_owner_face_show_interaction_mask(
            &browser,
            &owner,
            &face,
            &returning,
            &stale,
            crate::MASK_SOURCE,
            "browser-graphical",
        )
        .is_err());
    }
}
