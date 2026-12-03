//! CPU metadata fabrication from two nonenvironmental checked workset entries.
use super::source_definitions::*;
use conduit_core as c;
use conduit_embedded_build::{SelectedSoftwareBounds, SelectedSoftwareOffer};
use conduit_plot as p;
use sha2::{Digest, Sha256};

fn workset() -> (Vec<p::ExpandedAuthoringPlot>, c::CapabilityOffer) {
    let kind = c::Kind {
        kind_id: "fixture/ping".into(),
        kind_contract_revision: "fixture/ping@1".into(),
        startup_parameters: vec![],
        shorthand: None,
        inputs: vec![],
        outputs: vec![],
        configuration: vec![],
        semantic_laws: vec![],
        limits: c::CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: 1,
        },
    };
    let mut startup = p::StartupCatalog::new();
    startup
        .insert(p::KindSignature {
            kind: kind.kind_id.as_str().into(),
            startup_parameters: vec![],
        })
        .unwrap();
    let mut catalog = p::ProfileCatalog::new();
    catalog
        .insert(p::KindProjection {
            kind_id: kind.kind_id.clone(),
            kind_contract_revision: kind.kind_contract_revision.clone(),
            inputs: vec![],
            outputs: vec![],
            configuration: vec![],
        })
        .unwrap();
    let syntax = p::parse_syntax_document(
        "plot first {\n operation: fixture/ping\n}\nplot second {\n operation: fixture/ping\n}\n",
    );
    assert!(syntax.diagnostics.is_empty());
    let checked = p::check_syntax_document(&syntax, &startup).unwrap();
    let workset = p::prepare_checked_workset(
        &checked,
        &catalog,
        &["second", "first"],
        p::CheckedWorksetBounds {
            maximum_entries: 2,
            maximum_nodes_per_entry: 1,
            maximum_cords_per_entry: 0,
        },
    )
    .unwrap();
    let offer = c::BackOfferBuilder::new(
        kind,
        c::Back {
            capability_id: "fixture/ping-software".into(),
            execution_profile_id: "fixture/metadata@1".into(),
            implementation_id: "fixture/ping-software@1".into(),
            artifact_id: "fixture/ping-artifact@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build();
    (workset, offer)
}
fn bounds() -> SourceDefinitionBounds {
    SourceDefinitionBounds {
        maximum_entries: 2,
        software: SelectedSoftwareBounds {
            maximum_nodes: 1,
            maximum_offers: 1,
            maximum_image_bytes: 4096,
            maximum_expanded_offer_bytes: 8192,
            maximum_total_image_bytes: 4096,
            maximum_total_expanded_bytes: 8192,
        },
        maximum_total_image_bytes: 8192,
        maximum_total_expanded_bytes: 16384,
    }
}
#[test]
fn checked_workset_selection_preserves_original_identity_and_resolvable_offer_images() {
    let (workset, offer) = workset();
    let software = [SelectedSoftwareOffer {
        node: 0,
        offer: &offer,
        configuration: &[],
    }];
    let selections: Vec<_> = workset
        .iter()
        .enumerate()
        .map(|(entry, source)| SourceDefinitionSelection {
            entry,
            expanded_plot_id: &source.expanded.expanded_plot_id,
            software: &software,
        })
        .collect();
    let prepared = prepare_source_definitions(&workset, &selections, bounds()).unwrap();
    for (entry, record) in prepared.iter().enumerate() {
        assert_eq!(record.entry, entry);
        assert!(core::ptr::eq(record.source, &workset[entry]));
        assert_eq!(record.software.len(), 1);
        assert_eq!(record.software[0].node, 0);
        let bytes = &record.software[0].image;
        let images = [conduit_wire::CapabilityOfferImage {
            sha256: Sha256::digest(bytes).into(),
            bytes,
        }];
        let decoded = conduit_wire::resolve_capability_offer_images(
            &images,
            &mut [0; 8192],
            conduit_wire::CapabilityOfferImageLimits {
                maximum_offers: 1,
                maximum_image_bytes: 4096,
                maximum_expanded_offer_bytes: 8192,
                maximum_total_image_bytes: 4096,
                maximum_total_expanded_bytes: 8192,
            },
        )
        .unwrap();
        assert_eq!(decoded.as_slice(), std::slice::from_ref(&offer));
    }
}
#[test]
fn missing_reordered_foreign_and_globally_oversized_selections_refuse() {
    let (workset, offer) = workset();
    let software = [SelectedSoftwareOffer {
        node: 0,
        offer: &offer,
        configuration: &[],
    }];
    let mut selections: Vec<_> = workset
        .iter()
        .enumerate()
        .map(|(entry, source)| SourceDefinitionSelection {
            entry,
            expanded_plot_id: &source.expanded.expanded_plot_id,
            software: &software,
        })
        .collect();
    assert!(prepare_source_definitions(&workset, &selections[..1], bounds()).is_err());
    selections.swap(0, 1);
    assert!(prepare_source_definitions(&workset, &selections, bounds()).is_err());
    selections.swap(0, 1);
    selections[0].expanded_plot_id = &workset[1].expanded.expanded_plot_id;
    assert!(prepare_source_definitions(&workset, &selections, bounds()).is_err());
    selections[0].expanded_plot_id = &workset[0].expanded.expanded_plot_id;
    let complete = prepare_source_definitions(&workset, &selections, bounds()).unwrap();
    let total = complete
        .iter()
        .flat_map(|entry| &entry.software)
        .map(|item| item.image.len())
        .sum::<usize>();
    let expanded = complete
        .iter()
        .flat_map(|entry| &entry.software)
        .map(|item| item.expanded_offer_bytes)
        .sum::<usize>();
    let mut short = bounds();
    short.maximum_total_image_bytes = total - 1;
    assert!(prepare_source_definitions(&workset, &selections, short).is_err());
    let mut short = bounds();
    short.maximum_total_expanded_bytes = expanded - 1;
    assert!(prepare_source_definitions(&workset, &selections, short).is_err());
    let invalid_node = [SelectedSoftwareOffer {
        node: 1,
        offer: &offer,
        configuration: &[],
    }];
    selections[0].software = &invalid_node;
    assert!(prepare_source_definitions(&workset, &selections, bounds()).is_err());
    selections[0].software = &software;
    let mut short = bounds();
    short.maximum_entries = 1;
    assert!(prepare_source_definitions(&workset, &selections, short).is_err());
}
