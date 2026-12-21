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
fn resident_chat_processing_requires_exact_checked_image_selection() {
    let offers = conduit_std_offers::resident_chat_processing_offers();
    let declarations = offers
        .iter()
        .map(|offer| {
            format!(
                "  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
                offer.kind_id.as_str(),
                offer.implementation.implementation_id.as_str()
            )
        })
        .collect::<String>();
    let selected = SOURCE.replace("  need =", &format!("{declarations}  need ="));
    let baseline = host(&image(SOURCE), "boot/chat-baseline").unwrap();
    let initialized = host(&image(&selected), "boot/chat-selected").unwrap();
    for offer in offers {
        assert!(!baseline.advertisement().capabilities.contains(&offer));
        assert!(initialized.advertisement().capabilities.contains(&offer));
    }
}

#[test]
#[ignore = "requires the selected local Ollama model"]
fn checked_image_binds_only_the_exact_retained_streaming_model_and_pools() {
    use crate::hosted_local_model::{
        resource_offers, HostedLocalModelAdapter, LocalModelKindProfile, OllamaDiscovery,
    };
    use conduit_std_offers::installed_model as model;

    let name = std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").unwrap();
    let endpoint = std::env::var("CONDUIT_PROOF_OLLAMA").unwrap();
    let discover = || {
        OllamaDiscovery::discover_at(&endpoint, &name)
            .unwrap()
            .initialize(4096, vec![LocalModelKindProfile::StreamGenerateTurns])
            .unwrap()
    };
    let adapter = discover();
    let offer = adapter.offer().clone();
    let identity = &offer.identity.model_content_identity;
    let mut declarations = format!(
        "  base = {{kind: {:?}, implementation: {:?}, initialization: {{model_content_identity: {identity:?}}}}}\n  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
        model::BASE,
        model::LOCAL_MODEL_IMPLEMENTATION,
        model::LLM_STREAM_GENERATE_TURNS_KIND,
        model::LOCAL_MODEL_IMPLEMENTATION,
    );
    let resources = resource_offers(&offer.limits);
    for resource in &resources {
        let scale = match resource.class_id.as_str() {
            model::LOCAL_MODEL_MEMORY_RESOURCE => 1024 * 1024,
            model::LOCAL_MODEL_QUEUE_KIB_RESOURCE => 1024,
            _ => 1,
        };
        declarations.push_str(&format!(
            "  need = {{id: {:?}, class: {:?}, slots: {}, bytes: {}}}\n",
            resource.pool_id.as_str(),
            resource.class_id.as_str(),
            resource.capacity_units,
            u64::from(resource.capacity_units) * scale,
        ));
    }
    let source = SOURCE
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("target =") {
                r#"  target = {architecture: "x86_64", machine: "computer", os: "linux"}"#
            } else if line.contains("raspberry-pi-os/serial@1") {
                ""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        .replace("  limits =", &format!("{declarations}  limits ="));
    let catalog = conduit_workspace_make::catalog();
    let check = |source| {
        check_host_configuration(
            parse_host_configuration_conduit(source).unwrap(),
            &catalog,
            &conduit_workspace_make::package_set(),
        )
        .unwrap()
    };
    let prepare = |source, adapter| {
        StdHost::from_selected_timer_and_local_model_image(
            StdHostConfig {
                host_id: "proof/model-image".into(),
                boot_id: "boot/model-image".into(),
                offer_generation: OfferGeneration(1),
            },
            &image(source),
            &catalog,
            &check(source),
            Box::new(adapter),
        )
    };
    let selected = prepare(&source, adapter).unwrap();
    assert!(selected.image_identity().is_some());
    assert!(selected.local_model.is_some());
    assert!(offer
        .capability_offers()
        .unwrap()
        .iter()
        .all(|offer| selected.advertisement().capabilities.contains(offer)));
    assert!(resources
        .iter()
        .all(|pool| selected.advertisement().resources.contains(pool)));
    assert!(prepare(&source.replace(identity, "wrong-model"), discover()).is_err());
}

#[test]
fn image_context_is_bound_to_the_retained_body_before_the_offer_is_published() {
    let offer = conduit_std_offers::body_conversation_context_std_offer();
    let source = SOURCE.replace(
        "  need =",
        &format!(
            "  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n  need =",
            offer.kind_id.as_str(),
            offer.implementation.implementation_id.as_str()
        ),
    );
    let config = StdHostConfig {
        host_id: "host/image-context".into(),
        boot_id: "boot/image-context".into(),
        offer_generation: OfferGeneration(1),
    };
    let catalog = conduit_workspace_make::catalog();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &conduit_workspace_make::package_set(),
    )
    .unwrap();
    let selected = image(&source);
    let body_id = |sequence| {
        conduit_body::Body::born(
            "source/context-image".into(),
            "checked/context-image".into(),
            sequence,
            "sign/context-born".into(),
        )
        .unwrap()
        .body_id
    };
    let body = body_id(1);
    let foreign = body_id(2);
    assert!(host(&selected, "boot/missing-context").is_err());
    let mut unselected = host(&image(SOURCE), "boot/no-context").unwrap();
    assert!(unselected.prepare_body_conversation_context(&body).is_err());
    let memory = crate::kernel_preparation::StagedImageMemory::verified(
        &config, &selected, &checked, &catalog,
    )
    .unwrap();
    let context = crate::BodyConversationContextSource::prepare_for_image(&body, &memory).unwrap();
    let mut initialized = StdHost::from_selected_initial_bases(
        config.clone(),
        &selected,
        &catalog,
        InitialBases {
            conversation_context: Some(context),
            memory: Some(memory),
            ..InitialBases::default()
        },
    )
    .unwrap();
    let published = initialized.advertisement().clone();
    assert!(published.capabilities.contains(&offer));
    initialized
        .prepare_body_conversation_context(&body)
        .unwrap();
    assert!(initialized
        .prepare_body_conversation_context(&foreign)
        .is_err());
    assert_eq!(initialized.advertisement(), &published);
}
