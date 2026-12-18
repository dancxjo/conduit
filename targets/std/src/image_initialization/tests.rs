use super::*;
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot, parse_syntax_document, ProfileCatalog,
    StartupCatalog,
};

const SOURCE: &str = include_str!("../../profiles/raspberry-pi-3-tick-workset.host.conduit");
fn image(source: &str) -> HostImage {
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/selected-timer".into(),
            toolchain_available: true,
        },
    )
    .unwrap()
    .0
}
fn host(image: &HostImage, boot: &str) -> Result<StdHost, String> {
    StdHost::from_selected_timer_image(
        StdHostConfig {
            host_id: "fixture/pi3".into(),
            boot_id: boot.into(),
            offer_generation: OfferGeneration(1),
        },
        image,
        &conduit_workspace_make::catalog(),
    )
}
#[test]
fn selected_recurring_timer_does_not_advertise_unselected_finite_timer() {
    let source = SOURCE
        .replace("time/tick", conduit_time::TIME_EVERY_KIND)
        .replace(
            conduit_std_offers::TICK_IMPLEMENTATION,
            conduit_std_offers::TIME_EVERY_IMPLEMENTATION,
        );
    let selected = image(&source);
    let initialized = host(&selected, "boot/selected-every").unwrap();
    let implements = |id: &str| {
        initialized
            .advertisement()
            .capabilities
            .iter()
            .any(|offer| offer.implementation.implementation_id.as_str() == id)
    };
    assert!(implements(conduit_std_offers::TIME_EVERY_IMPLEMENTATION));
    assert!(!implements(conduit_std_offers::TICK_IMPLEMENTATION));
}

#[test]
fn checked_context_source_keeps_its_offer_when_owner_publishes_first_snapshot() {
    use crate::hosted_body_conversation_context::BodyConversationContextPoll;
    use crate::kernel_preparation::StagedImageMemory;

    let source = SOURCE.replace(
        "  limits =",
        concat!(
            "  capability = {kind: \"body/conversation-context\", ",
            "pinned_implementation: \"std/body-conversation-context@2\"}\n  limits ="
        ),
    );
    let image = image(&source);
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let config = StdHostConfig {
        host_id: "fixture/context".into(),
        boot_id: "boot/context".into(),
        offer_generation: OfferGeneration(1),
    };
    let memory = StagedImageMemory::verified(&config, &image, &checked, &catalog).unwrap();
    let mut host = StdHost::from_selected_initial_bases(
        config.clone(),
        &image,
        &catalog,
        InitialBases {
            memory: Some(memory),
            ..InitialBases::default()
        },
    )
    .unwrap();
    let advertisement = host.advertisement().clone();
    assert!(advertisement
        .capabilities
        .contains(&conduit_std_offers::body_conversation_context_std_offer()));
    let context_source = host.body_conversation_context_source().unwrap();
    assert_eq!(
        context_source.poll_after(None, |_| ()),
        BodyConversationContextPoll::Pending
    );

    host.install_body_conversation_context(&crate::body_chat_tests::context())
        .unwrap();
    assert_eq!(host.advertisement(), &advertisement);
    assert!(matches!(
        context_source.poll_after(None, conduit_chat::decode_body_conversation_context),
        BodyConversationContextPoll::Current { value: Ok(_), .. }
    ));
}

#[test]
fn checked_image_refuses_an_unselected_context_source_before_mutating_host_truth() {
    let mut host = host(&image(SOURCE), "boot/no-context").unwrap();
    let advertisement = host.advertisement().clone();

    let error = host
        .install_body_conversation_context(&crate::body_chat_tests::context())
        .unwrap_err();
    assert!(error.contains("did not initialize the exact Body context source"));
    assert_eq!(host.advertisement(), &advertisement);
    assert!(host.body_conversation_context_source().is_none());
}

fn plan(host: &StdHost) -> conduit_core::Plan {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_time::install_tick_catalog(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile).unwrap();
    let checked = check_syntax_document(
        &parse_syntax_document(
            "plot clock-demo {\nclock: time/tick(count = 1, period-ms = 0)\n}\n",
        ),
        &startup,
    )
    .unwrap();
    let expanded = expand_canonical_plot(&checked, "clock-demo", &profile).unwrap();
    host.plan_expanded_local(&expanded).unwrap()
}
#[test]
fn selected_timer_preserves_actual_registry_and_only_authored_capacity() {
    let image = image(SOURCE);
    let host = host(&image, "boot/a").unwrap();
    assert_eq!(host.advertisement.resources.len(), 1);
    assert_eq!(host.advertisement.resources[0].capacity_units, 8);
    assert_eq!(host.advertisement.capabilities.len(), 1);
    assert_eq!(host.base_registry.entries().len(), 1);
    assert_eq!(
        host.base_registry.entries()[0].provider_instance_id,
        host.advertisement.bases[0].provider_instance_id
    );
    assert_eq!(
        host.image_identity().unwrap().image_id,
        image.manifest.image_id
    );
    assert!(!host.advertisement.bases.iter().any(|base| base
        .mechanism_family
        .as_str()
        .contains("file")
        || base.mechanism_family.as_str().contains("serial")));
    assert!(host.kernel_resources.is_idle());
}
#[test]
fn selected_timer_boot_does_not_grant_unaccounted_play_storage() {
    let image = image(&SOURCE.replace("slots: 8", "slots: 1"));
    let mut first = host(&image, "boot/a").unwrap();
    let plan = plan(&first);
    let error = first
        .kernel_resources
        .prepare_and_reserve_plans(&first.advertisement, &[(&plan, false)])
        .unwrap_err();
    assert!(
        error.contains("complete ordinary managed-memory accounting"),
        "{error}"
    );
    assert!(first.kernel_resources.is_idle());
    let mut fresh = host(&image, "boot/b").unwrap();
    let stale = fresh
        .kernel_resources
        .prepare_and_reserve_plans(&fresh.advertisement, &[(&plan, false)])
        .unwrap_err();
    assert!(stale.contains("stale Host/Boot/offer"), "{stale}");
    assert!(fresh.kernel_resources.is_idle());
}

#[test]
fn duplicate_pools_aggregate_capacity_and_unsupported_operations_refuse() {
    // Each pool individually fits 128; the two together exceed the selected ceiling.
    let source = SOURCE.replace("slots: 8", "slots: 100").replace("  limits =", "  need = {id: \"timer/second\", class: \"conduit.resource/timer-slot@1\", slots: 100, bytes: 512}\n  limits =");
    assert!(host(&image(&source), "boot/a")
        .err()
        .unwrap()
        .contains("aggregate"));
    let mut duplicate = image(SOURCE);
    duplicate
        .manifest
        .resource_budgets
        .push(duplicate.manifest.resource_budgets[0].clone());
    duplicate.payload.resource_budgets = duplicate.manifest.resource_budgets.clone();
    assert!(host(&duplicate, "boot/a").is_err());
    let mut unsupported = image(SOURCE);
    unsupported
        .manifest
        .implementations
        .push("std/kernel-file-copy@1".into());
    unsupported.payload.implementations = unsupported.manifest.implementations.clone();
    assert!(host(&unsupported, "boot/a")
        .err()
        .unwrap()
        .contains("workset"));
    let mut mismatch = image(SOURCE);
    mismatch.manifest.bounds.timer_slots += 1;
    assert!(host(&mismatch, "boot/a")
        .err()
        .unwrap()
        .contains("manifest/payload"));
}

#[test]
fn selected_image_reconfiguration_refuses_without_losing_current_providers() {
    let image = image(SOURCE);
    let mut current = host(&image, "boot/original").unwrap();
    let advertisement = current.advertisement.clone();
    let bases = current.base_registry.entries().to_vec();
    let refused = current
        .set_declared_name(HostDeclaredName::new("other-host").unwrap())
        .unwrap_err();
    assert!(refused.contains("fresh checked construction"));
    assert_eq!(current.advertisement, advertisement);
    assert_eq!(current.base_registry.entries(), bases);
    assert_eq!(
        current.image_identity().unwrap().image_id,
        image.manifest.image_id
    );
    assert!(current.kernel_resources.is_idle());
    let next = host(&image, "boot/replacement").unwrap();
    assert_ne!(next.advertisement.boot_id, advertisement.boot_id);
    assert_eq!(
        next.image_identity().unwrap().image_id,
        image.manifest.image_id
    );
}

mod execution_refusal;
mod reconfiguration;

mod funded_execution;
mod owner_identity;

#[cfg(all(
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod startup;

#[test]
fn checked_image_advertises_only_selected_native_chat_face_backs() {
    let offers = conduit_std_offers::native_chat_face_offers();
    let native_state = &offers[2];
    let pinned = format!(
        "  capability = {{kind: \"{}\", pinned_implementation: \"{}\"}}\n  need =",
        native_state.kind_id.as_str(),
        native_state.implementation.implementation_id.as_str(),
    );
    let selected = image(&SOURCE.replace("  need =", &pinned));
    let current = host(&selected, "boot/native-chat-state").unwrap();
    let current = &current.advertisement().capabilities;

    assert_eq!(
        current
            .iter()
            .find(|candidate| candidate.capability_id == native_state.capability_id),
        Some(native_state),
    );
    for unselected in &offers[..2] {
        assert!(!current.iter().any(|candidate| {
            candidate.implementation.implementation_id
                == unselected.implementation.implementation_id
        }));
    }
    assert!(native_state.host_calls.iter().all(|call| {
        selected
            .manifest
            .host_calls
            .iter()
            .any(|contract| contract == call.contract_id.as_str())
    }));
}

#[test]
fn checked_image_seals_native_chat_face_placements_from_the_retained_offers() {
    let offers = conduit_std_offers::native_chat_face_offers();
    let mut pins = String::new();
    for offer in &offers {
        use std::fmt::Write as _;
        writeln!(
            pins,
            "  capability = {{kind: \"{}\", pinned_implementation: \"{}\"}}",
            offer.kind_id.as_str(),
            offer.implementation.implementation_id.as_str(),
        )
        .unwrap();
    }
    pins.push_str("  need =");
    let current = host(
        &image(&SOURCE.replace("  need =", &pins)),
        "boot/native-chat-plan",
    )
    .unwrap();
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
    conduit_chat::install_browser_chat_catalogs(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile).unwrap();
    let checked = check_syntax_document(
        &parse_syntax_document(
            r#"plot resident-chat-face (
                >> message: Text...| <= 256B
                face: Face...| >>
            ) {
                available: boolean/literal(value = true)
                connection: chat/current-connection
                chat: chat/state
                available.value >> connection.source
                connection.value >> chat.live
                message >> chat.message
                chat.face >> face
            }."#,
        ),
        &startup,
    )
    .unwrap();
    use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
    let authored =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "resident-chat-face", &profile)
            .unwrap();
    let hosts = core::slice::from_ref(current.advertisement());
    let placements =
        conduit_planner::default_expanded_placements(&authored.expanded, hosts).unwrap();
    let fore_bounds = [
        ("message", PortDirection::Input, 256),
        (
            "face",
            PortDirection::Output,
            conduit_face::MAX_FACE_TOTAL_BYTES as u32,
        ),
    ]
    .into_iter()
    .map(|(port, direction, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: port_id(port),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authored,
        hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &Default::default(),
            line_candidates: &Default::default(),
            connection_item_capacity: 1,
            connection_byte_capacity: 1,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &fore_bounds,
    )
    .unwrap();
    assert!(conduit_core::verify_plan(&plan));
    let fragment = &plan.fragments[0];
    assert_eq!(fragment.host_id, current.advertisement().host_id);
    assert_eq!(fragment.boot_id, current.advertisement().boot_id);
    assert_eq!(
        fragment.offer_generation,
        current.advertisement().offer_generation
    );
    assert_eq!(fragment.placements.len(), offers.len());
    for offer in offers {
        let placement = fragment
            .placements
            .iter()
            .find(|gear| gear.implementation_id == offer.implementation.implementation_id)
            .unwrap();
        assert_eq!(placement.artifact_id, offer.implementation.artifact_id);
        assert_eq!(
            placement.kind_contract_revision,
            offer.kind_contract_revision
        );
        assert_eq!(placement.host_calls, offer.host_calls);
    }
}
