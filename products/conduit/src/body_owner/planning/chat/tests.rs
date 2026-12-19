use super::*;

#[test]
fn owner_chat_plan_admits_exact_fores_and_respects_each_selected_cord() {
    let source = crate::plot_source::parse(
        r#"plot resident-chat (
            >> chat-interaction: FaceInteraction...|
            chat-face: Face...| >>
        ) {
            available: boolean/literal(value = true)
            connection: chat/current-connection
            submit: chat/submit(action = "chat/send", maximum-message-bytes = 64)
            ui: chat/state(maximum-message-bytes = 256)
            available.value >> connection.source
            connection.value >> ui.live
            chat-interaction >> submit.interaction
            submit.message >> ui.message
            ui.face >> chat-face
        }."#,
    )
    .unwrap();
    let plot = source.expand_entry_for_authoring().unwrap();
    let host = conduit_std_host::StdHost::new_with_config(conduit_std_host::StdHostConfig {
        host_id: "host/owner-chat-plan".into(),
        boot_id: "boot/owner-chat-plan".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    });
    let mut advertised = host.advertisement().clone();
    advertised.capabilities = conduit_std_offers::native_chat_face_offers()
        .into_iter()
        .collect();
    advertised
        .capabilities
        .push(conduit_std_offers::native_chat_submit_offer());
    let hosts = [advertised];
    let placements = conduit_planner::default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let mut cords = BTreeMap::new();
    let mut boundaries = BTreeMap::new();

    admit(&plot, &placements, &hosts[0], &mut cords, &mut boundaries).unwrap();
    assert_eq!(boundaries.len(), 2);
    assert_eq!(cords.len(), 3);
    for ((_, port, _, _), limit) in &cords {
        assert_eq!(limit.item_capacity, 1);
        if port.as_str() == "message" {
            assert!(limit.byte_capacity >= 64);
        } else {
            assert_eq!(limit.byte_capacity, conduit_core::BOOL_ENCODED_LEN as u32);
        }
    }
    let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
        &plot,
        &hosts,
        &placements,
        &[conduit_core::BaseImplementationId::from(
            "conduit.base/local@1",
        )],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 1,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &cords,
        &boundaries,
    )
    .unwrap();
    assert!(conduit_core::verify_plan(&plan));
}
