use conduit_ai::{
    exact_vector_search_offer, install_vector_search_catalog, SimilarityMetric,
    VECTOR_SEARCH_RESOURCE_CLASS,
};
use conduit_core::{
    resource_offer, BaseImplementationId, BootId, CapabilityOffer, HostAdvertisement, HostId,
    HostProfileId, OfferGeneration, PROTOCOL_VERSION,
};
use conduit_face::{FaceAspect, FacePropertyValue};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot, parse_syntax_document, ProfileCatalog,
    StartupCatalog,
};
use conduit_std_host::hosted_vector_index::{
    hosted_hnsw_vector_search_offer, HostedHnswProfile, HostedHnswProviderIdentity,
};

use crate::portable_graph_projection::plan_test_support::projected_property_names;
use crate::portable_projection::ContentBuilder;
use crate::PatchbayGraph;

const SOURCE: &str = "plot retrieval {\n search: retrieval/vector-search(4096, 8192, 1024, 8)\n}\n";
const VECTOR_WORK_UNITS: u32 = 65_536;

fn expanded() -> conduit_plot::ExpandedCanonicalPlot {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    install_vector_search_catalog(&mut startup, &mut profiles).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
    expand_canonical_plot(&checked, "retrieval", &profiles).unwrap()
}

fn host(name: &str, capability: CapabilityOffer) -> HostAdvertisement {
    HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: HostId::from(format!("host/{name}")),
        boot_id: BootId::from(format!("boot/{name}")),
        offer_generation: OfferGeneration(1),
        profile: HostProfileId::from(format!("host/{name}@1")),
        bases: vec![],
        resources: vec![resource_offer(
            &format!("pool/{name}/vector-index"),
            VECTOR_SEARCH_RESOURCE_CLASS,
            VECTOR_WORK_UNITS,
        )],
        capabilities: vec![capability],
        planner_capabilities: Vec::new(),
    }
}

fn plan(
    expanded: &conduit_plot::ExpandedCanonicalPlot,
    host: HostAdvertisement,
) -> conduit_core::Plan {
    let placements =
        conduit_planner::default_expanded_placements(expanded, core::slice::from_ref(&host))
            .unwrap();
    conduit_planner::plan_expanded_canonical(
        expanded,
        core::slice::from_ref(&host),
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
    )
    .unwrap()
}

#[test]
fn unchanged_semantics_disclose_distinct_exact_and_hnsw_realizations() {
    let expanded = expanded();
    let exact = plan(
        &expanded,
        host("exact", exact_vector_search_offer("exact-process").unwrap()),
    );
    let hnsw = plan(
        &expanded,
        host(
            "hnsw",
            hosted_hnsw_vector_search_offer(
                &HostedHnswProviderIdentity::reviewed("hnsw-process").unwrap(),
                HostedHnswProfile {
                    metric: SimilarityMetric::CosineSimilarity,
                    seed: 7,
                    ef_construction: 32,
                    ef_search: 16,
                },
            )
            .unwrap(),
        ),
    );

    let exact_structure = projected_property_names(&expanded, &exact, FaceAspect::Structure);
    let hnsw_structure = projected_property_names(&expanded, &hnsw, FaceAspect::Structure);
    assert_eq!(exact_structure, hnsw_structure);
    assert!(exact_structure.iter().any(|(name, value)| {
        name == "kind-id"
            && value == &FacePropertyValue::Identity(conduit_ai::VECTOR_SEARCH_KIND.into())
    }));
    for forbidden in [
        "implementation-id",
        "execution-profile-id",
        "vector-search-proof-class",
        "vector-index-resource",
    ] {
        assert!(!exact_structure.iter().any(|(name, _)| name == forbidden));
    }

    let exact_plan = projected_property_names(&expanded, &exact, FaceAspect::Plan);
    let hnsw_plan = projected_property_names(&expanded, &hnsw, FaceAspect::Plan);
    assert!(exact_plan.iter().any(|(name, value)| {
        name == "vector-search-proof-class"
            && value == &FacePropertyValue::Text("deterministic-exact".into())
    }));
    assert!(hnsw_plan.iter().any(|(name, value)| {
        name == "vector-search-proof-class"
            && value == &FacePropertyValue::Text("approximate".into())
    }));
    assert!(hnsw_plan.iter().any(|(name, value)| {
        name == "execution-profile-id"
            && matches!(value, FacePropertyValue::Identity(profile) if profile.contains("hnsw/cosine") && profile.contains("ef-search-16"))
    }));
    assert!(exact_plan.iter().any(|(name, value)| {
        name == "vector-index-resource"
            && matches!(value, FacePropertyValue::Text(resource) if resource.contains("pool=pool/exact/vector-index") && resource.contains("class=resource/vector-index@1"))
    }));
    assert!(hnsw_plan.iter().any(|(name, value)| {
        name == "vector-index-resource"
            && matches!(value, FacePropertyValue::Text(resource) if resource.contains("pool=pool/hnsw/vector-index") && resource.contains("units=65536"))
    }));
}

#[test]
fn unknown_vector_implementation_does_not_invent_a_proof_class() {
    let expanded = expanded();
    let plan = plan(
        &expanded,
        host("exact", exact_vector_search_offer("exact-process").unwrap()),
    );
    let graph = PatchbayGraph::from_expanded(&expanded).unwrap();
    let gear = &graph.gears[0];
    let mut placement = plan.fragments[0].placements[0].clone();
    placement.implementation_id = "unknown/vector-search@1".into();
    let mut content = ContentBuilder::new();
    crate::portable_vector_search_projection::append_vector_search_realization(
        &mut content,
        "gear/vector-search",
        gear,
        &placement,
    );

    assert!(!content
        .properties
        .iter()
        .any(|property| property.name == "vector-search-proof-class"));
    assert!(content
        .properties
        .iter()
        .any(|property| property.name == "vector-index-resource"));
}
