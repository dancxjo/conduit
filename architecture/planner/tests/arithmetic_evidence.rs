use conduit_core::*;
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::*;
use std::collections::BTreeMap;

const SOURCE: &str = "type Interval = {\n start: U64 in 0..=9\n end: U64 in 0..=9\n where .start <= .end\n}\nplot difference (\n >> interval: Interval <= 256B\n result: U64 >>\n) = (.end - .start)\n";

fn plan(authoring: &ExpandedAuthoringPlot, offer: CapabilityOffer) -> Plan {
    let host = HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: HostId::from("fixture/host"),
        boot_id: BootId::from("fixture/boot"),
        offer_generation: OfferGeneration(1),
        profile: HostProfileId::from("fixture/host@1"),
        bases: vec![],
        resources: vec![],
        planner_capabilities: vec![],
        capabilities: vec![offer],
    };
    let placements =
        default_expanded_placements(&authoring.expanded, std::slice::from_ref(&host)).unwrap();
    let boundaries = authoring
        .front
        .inputs()
        .iter()
        .chain(authoring.front.outputs())
        .map(|port| {
            (
                ForeBoundaryKey {
                    direction: port.direction,
                    front_port_id: port.port_id.clone(),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: 256,
                },
            )
        })
        .collect();
    plan_expanded_authoring_with_options(
        authoring,
        &[host],
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 256,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap()
}

#[test]
fn evidence_corresponds_to_the_checked_placement_and_independently_expected_back() {
    let startup = StartupCatalog::new();
    let profiles = ProfileCatalog::new();
    let checked = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "difference", &profiles).unwrap();
    let gear = &authored.expanded.gears[0];
    let claim = ArithmeticEvidence::from_expanded(&authored.expanded, &gear.gear_id).unwrap();
    let verified = claim
        .verify(SOURCE, "difference", &gear.gear_id, &startup, &profiles)
        .unwrap();
    let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
        panic!("checked portable program");
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    let offer = conduit_std_offers::pure_expression_local_offer(&program).unwrap();
    let original = plan(&authored, offer.clone());
    let placement = &original.fragments[0].placements[0];
    let anchor = ArithmeticBackAnchor {
        placement_id: &placement.placement_id,
        implementation_id: &offer.implementation.implementation_id,
        execution_profile_id: &offer.implementation.execution_profile_id,
        artifact_id: &offer.implementation.artifact_id,
    };
    verified.verify_placement(&original, &anchor).unwrap();

    let mut replacement = offer.clone();
    replacement.implementation.artifact_id = ArtifactId::from("fixture/different-artifact");
    let changed = plan(&authored, replacement);
    assert!(verify_plan(&changed));
    let replacement_anchor = ArithmeticBackAnchor {
        placement_id: &changed.fragments[0].placements[0].placement_id,
        ..anchor
    };
    assert_eq!(
        verified.verify_placement(&changed, &replacement_anchor),
        Err(ArithmeticEvidenceRefusal::Placement)
    );

    let mut malformed = original.clone();
    malformed.fragments[0].placements[0].configuration.clear();
    assert_eq!(
        verified.verify_placement(&malformed, &anchor),
        Err(ArithmeticEvidenceRefusal::Plan)
    );
}
