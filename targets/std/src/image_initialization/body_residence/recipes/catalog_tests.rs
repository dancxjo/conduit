//! The bounded initializer must not inherit an extensible prerequisite graph.
use super::*;
use conduit_host_make::{ImplementationMetadata, PrerequisiteNode};

#[test]
fn exact_recipe_leaves_are_borrowed_and_external_graphs_are_refused() {
    let ty = StructuredInfoType::leaf(kind_id("value/bool")).unwrap();
    let initial = StructuredInfoValue::leaf(ty.clone(), vec![0]).unwrap();
    let offer = state_value_durable_std_offer("value/bool", &ty, &initial).unwrap();
    let id = offer.implementation.implementation_id.as_str().to_owned();
    let prerequisites = offer
        .host_calls
        .iter()
        .map(|p| PrerequisiteNode::HostCall(p.contract_id.as_str().into()))
        .chain(
            offer
                .resource_requirements
                .iter()
                .map(|p| PrerequisiteNode::Resource(p.class_id.as_str().into())),
        )
        .collect::<Vec<_>>();
    let leaf = prerequisites[0].clone();
    let mut catalog = MakeCatalog::canonical();
    catalog.implementations.insert(
        id.clone(),
        ImplementationMetadata {
            kind: offer.kind_id.as_str().into(),
            contract_revision: offer.kind_contract_revision.as_str().into(),
            targets: vec!["std/x86_64/computer".into()],
            prerequisites,
        },
    );
    for node in &catalog.implementations[&id].prerequisites {
        catalog.dependencies.remove(node);
    }
    let software = [offer];
    let tracking = crate::allocation_probe::begin();
    let accepted = preflight_catalog(&catalog, &software);
    assert_eq!(tracking.finish(), 0, "borrowed successful preflight");
    accepted.unwrap();

    catalog
        .dependencies
        .insert(leaf.clone(), vec![leaf.clone()]);
    assert!(
        preflight_catalog(&catalog, &software).is_err(),
        "recursive graph"
    );
    catalog.dependencies.insert(
        leaf.clone(),
        vec![PrerequisiteNode::Facility("foreign/unbounded-tree".into())],
    );
    assert!(
        preflight_catalog(&catalog, &software).is_err(),
        "external dependency"
    );
    catalog.dependencies.remove(&leaf);
    let original = catalog.implementations[&id].prerequisites.clone();
    catalog
        .implementations
        .get_mut(&id)
        .unwrap()
        .prerequisites
        .push(leaf);
    assert!(
        preflight_catalog(&catalog, &software).is_err(),
        "duplicate leaf"
    );
    catalog.implementations.get_mut(&id).unwrap().prerequisites = original;
    catalog
        .implementations
        .get_mut(&id)
        .unwrap()
        .contract_revision
        .push_str("-foreign");
    assert!(
        preflight_catalog(&catalog, &software).is_err(),
        "foreign recipe"
    );
}
