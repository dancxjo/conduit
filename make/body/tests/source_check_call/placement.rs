//! Checked IMAGE and runtime binding evidence. No physical Boot is assumed.
use super::*;
use conduit_host_make::{
    bind_runtime_offer, build_default_host_image, check_host_configuration,
    parse_host_configuration_conduit, BuildInputs, RuntimeBindingDiagnostic, RuntimeFacts,
    RuntimeOfferInputs,
};

fn without_compiler(name: &str, source: &str, provider: &BaseProviderEntry) -> HostAdvertisement {
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let (image, bytes) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: format!("fixture/{name}"),
            toolchain_available: true,
        },
    )
    .unwrap();
    let manifest = &image.manifest;
    assert!(!manifest
        .base_selections
        .iter()
        .any(|b| b.kind == "language/source-compiler"));
    assert!(!manifest
        .implementations
        .iter()
        .any(|id| id == "std/bounded-source-check@1"));
    let bind = |candidate_bases| {
        bind_runtime_offer(
            manifest,
            &image,
            &bytes,
            &catalog,
            RuntimeOfferInputs {
                host_id: format!("host/{name}").into(),
                boot_id: format!("boot/{name}").into(),
                offer_generation: OfferGeneration(1),
                offer_sign_id: format!("sign/{name}").into(),
                host_profile: manifest.profile_id.clone().into(),
                candidate_bases,
                // A copied Fore-compatible offer and descriptive readiness cannot
                // turn a Base-owned Host Call into a Base-free implementation.
                candidate_capabilities: provider.capabilities.clone(),
                planner_capabilities: vec![],
                facts: RuntimeFacts {
                    authority_ready: true,
                    initialized_base_kinds: [provider.mechanism_family.as_str().to_owned()].into(),
                    initialized_driver_kinds: [provider.implementation_id.as_str().to_owned()]
                        .into(),
                    ready_resource_classes: [SOURCE_CHECK_RESOURCE.to_owned()].into(),
                    ..RuntimeFacts::default()
                },
            },
        )
    };
    assert!(matches!(bind(vec![provider.clone()]),
        Err(RuntimeBindingDiagnostic::UnexpectedBaseImplementation {kind, implementation})
        if kind == provider.mechanism_family.as_str() && implementation == provider.implementation_id.as_str()));
    let (_, ad) = bind(vec![]).unwrap().into_parts();
    assert!(!ad
        .capabilities
        .iter()
        .any(|offer| offer.kind_id.as_str() == SOURCE_CHECK_KIND));
    ad
}

#[test]
fn browser_native_and_embedded_images_cannot_borrow_the_checkers_provider() {
    let prepared = checker();
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    prepared
        .install_authoring(&mut startup, &mut profiles)
        .unwrap();
    let checked = check_syntax_document(&parse_syntax_document(CHECK), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "check-source", &profiles).unwrap();
    let mut owner = StdHost::new();
    let definition = support::definition(owner.advertisement(), &prepared);
    let provider = definition.base.clone();
    let capability = definition.grant.capability_id.clone();
    // SAFETY: Same bounded immutable analysis and independent provider as the
    // lifecycle tests. Only the owner installs it.
    unsafe {
        owner.install_immediate_native_source(definition, Box::new(prepared.into_provider()))
    }
    .unwrap_or_else(|(_, _, reason)| panic!("{reason}"));
    let mut hosts = Vec::new();
    for (name, source) in [
        (
            "browser",
            include_str!("../../../../targets/browser/profiles/browser-page.host.conduit"),
        ),
        (
            "native",
            include_str!("../../../../targets/conduitos/profiles/conduitos-native.host.conduit"),
        ),
        (
            "embedded",
            include_str!("../../../../targets/rp2040/profiles/pico-w.host.conduit"),
        ),
    ] {
        let ad = without_compiler(name, source, &provider);
        assert!(
            matches!(default_expanded_placements(&plot.expanded,std::slice::from_ref(&ad)),
            Err(PlannerError::UnknownCapability(kind)) if kind==SOURCE_CHECK_KIND)
        );
        hosts.push(ad);
    }
    assert!(matches!(default_expanded_placements(&plot.expanded,&hosts),
        Err(PlannerError::UnknownCapability(kind)) if kind==SOURCE_CHECK_KIND));
    hosts.push(owner.advertisement().clone());
    let choices = default_expanded_placements(&plot.expanded, &hosts).unwrap();
    assert_eq!(choices.by_gear.len(), 1);
    let choice = &choices.by_gear[&plot.expanded.gears[0].gear_id];
    assert_eq!(choice.host_id, owner.advertisement().host_id);
    assert_eq!(choice.capability_id, capability);
}
