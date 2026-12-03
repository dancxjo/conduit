#![cfg(feature = "offer-images")]
//! Explicit unrelated control Source; metadata equality is not Ready custody.
use conduit_core as c;
use conduit_embedded_build::*;
use conduit_plot::{self as p, PortableExpressionProgram};
use conduit_wire::{
    resolve_capability_offer_images, CapabilityOfferImage, CapabilityOfferImageLimits,
    DeflatedDocument,
};
use sha2::{Digest, Sha256};
fn fixture() -> (p::ExpandedCanonicalPlot, Vec<c::CapabilityOffer>) {
    let source="plot up (\n >> input: I32\n output: I32 >>\n) = (. + 1)\nplot down (\n >> input: I32\n output: I32 >>\n) = (. - 2)\nplot controls (\n >> left: I32\n >> right: I32\n first: I32 >>\n second: I32 >>\n) {\n a: up\n b: down\n left >> a.input\n right >> b.input\n a.output >> first\n b.output >> second\n}\n";
    let checked =
        p::check_syntax_document(&p::parse_syntax_document(source), &p::StartupCatalog::new())
            .unwrap();
    let expanded =
        p::expand_canonical_plot_for_authoring(&checked, "controls", &p::ProfileCatalog::new())
            .unwrap()
            .expanded;
    let offers = expanded
        .gears
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let c::ConfigurationValue::Text(encoded) = &g.configuration[0].value else {
                panic!("program")
            };
            let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
            let kind = conduit_semantic_catalog::pure_expression_contract(
                &program,
                c::PortTemporal::Value,
            )
            .unwrap();
            c::BackOfferBuilder::new(
                kind,
                c::Back {
                    capability_id: format!("control/offer/{i}").into(),
                    execution_profile_id: "control/profile@1".into(),
                    implementation_id: format!("control/implementation/{i}").into(),
                    artifact_id: "control/artifact@1".into(),
                    host_calls: vec![],
                    resource_requirements: vec![],
                    authority_requirements: vec![],
                },
            )
            .build()
        })
        .collect();
    (expanded, offers)
}
fn bounds() -> SelectedSoftwareBounds {
    SelectedSoftwareBounds {
        maximum_nodes: 2,
        maximum_offers: 2,
        maximum_image_bytes: 32768,
        maximum_expanded_offer_bytes: 32768,
        maximum_total_image_bytes: 65536,
        maximum_total_expanded_bytes: 65536,
    }
}
fn selection<'a>(
    s: &'a p::ExpandedCanonicalPlot,
    o: &'a [c::CapabilityOffer],
) -> Vec<SelectedSoftwareOffer<'a>> {
    [1usize, 0]
        .into_iter()
        .map(|i| SelectedSoftwareOffer {
            node: i as u16,
            offer: &o[i],
            configuration: &s.gears[i].configuration,
        })
        .collect()
}
#[test]
fn exact_selected_order_nodes_configuration_and_complete_offers_round_trip_through_current_wire() {
    let (source, offers) = fixture();
    let selected = selection(&source, &offers);
    let result = prepare_selected_software(&source, &selected, bounds()).unwrap();
    assert_eq!(result.iter().map(|r| r.node).collect::<Vec<_>>(), [1, 0]);
    for (r, s) in result.iter().zip(&selected) {
        assert_eq!(r.configuration, s.configuration);
        assert!(std::ptr::eq(r.offer, s.offer));
        let document = DeflatedDocument::parse_image(&r.image).unwrap();
        assert_eq!(r.expanded_offer_bytes, document.expanded_bytes());
        assert_eq!(
            r.expanded_offer_bytes,
            serde_json::to_vec(r.offer).unwrap().len()
        );
    }
    let images = result
        .iter()
        .map(|r| CapabilityOfferImage {
            sha256: Sha256::digest(&r.image).into(),
            bytes: &r.image,
        })
        .collect::<Vec<_>>();
    let mut scratch = vec![0; 32768];
    let actual = resolve_capability_offer_images(
        &images,
        &mut scratch,
        CapabilityOfferImageLimits {
            maximum_offers: 2,
            maximum_image_bytes: 32768,
            maximum_expanded_offer_bytes: 32768,
            maximum_total_image_bytes: 65536,
            maximum_total_expanded_bytes: 65536,
        },
    )
    .unwrap();
    assert_eq!(actual, [offers[1].clone(), offers[0].clone()]);
}
#[test]
fn all_selection_contracts_are_checked_before_any_image_generation() {
    let (source, offers) = fixture();
    let valid = &source.gears[0].configuration;
    let mut cases = Vec::new();
    let mut changed = offers[0].clone();
    changed.kind_id = "foreign/kind".into();
    cases.push(changed);
    let mut changed = offers[0].clone();
    changed.kind_contract_revision = "foreign/revision@1".into();
    cases.push(changed);
    let mut changed = offers[0].clone();
    changed.inputs[0].port_id = "foreign-port".into();
    cases.push(changed);
    let mut changed = offers[0].clone();
    changed.semantic_contract.laws.clear();
    cases.push(changed);
    for changed in cases {
        let selected = [
            SelectedSoftwareOffer {
                node: 1,
                offer: &offers[1],
                configuration: &source.gears[1].configuration,
            },
            SelectedSoftwareOffer {
                node: 0,
                offer: &changed,
                configuration: valid,
            },
        ];
        let error = prepare_selected_software(
            &source,
            &selected,
            SelectedSoftwareBounds {
                maximum_image_bytes: 0,
                ..bounds()
            },
        )
        .err()
        .unwrap();
        assert!(error.contains("differs from checked Source"), "{error}");
    }
    let mut foreign = valid.clone();
    foreign[0].value = c::ConfigurationValue::Text("changed program".into());
    let selected = [SelectedSoftwareOffer {
        node: 0,
        offer: &offers[0],
        configuration: &foreign,
    }];
    assert!(prepare_selected_software(&source, &selected, bounds()).is_err());
    let selected = [
        SelectedSoftwareOffer {
            node: 0,
            offer: &offers[0],
            configuration: valid,
        },
        SelectedSoftwareOffer {
            node: 0,
            offer: &offers[0],
            configuration: valid,
        },
    ];
    assert!(prepare_selected_software(&source, &selected, bounds())
        .err()
        .unwrap()
        .contains("duplicate"));
    let selected = [SelectedSoftwareOffer {
        node: 2,
        offer: &offers[0],
        configuration: valid,
    }];
    assert!(prepare_selected_software(&source, &selected, bounds())
        .err()
        .unwrap()
        .contains("node range"));
}
#[test]
fn per_image_expanded_and_aggregate_artifact_ceilings_accept_exact_and_refuse_one_short() {
    let (source, offers) = fixture();
    let selected = selection(&source, &offers);
    let prepared = prepare_selected_software(&source, &selected, bounds()).unwrap();
    let max_image = prepared.iter().map(|r| r.image.len()).max().unwrap();
    let max_expanded = prepared
        .iter()
        .map(|r| r.expanded_offer_bytes)
        .max()
        .unwrap();
    let total_image = prepared.iter().map(|r| r.image.len()).sum();
    let total_expanded = prepared.iter().map(|r| r.expanded_offer_bytes).sum();
    let exact = SelectedSoftwareBounds {
        maximum_nodes: 2,
        maximum_offers: 2,
        maximum_image_bytes: max_image,
        maximum_expanded_offer_bytes: max_expanded,
        maximum_total_image_bytes: total_image,
        maximum_total_expanded_bytes: total_expanded,
    };
    assert!(prepare_selected_software(&source, &selected, exact).is_ok());
    for short in [
        SelectedSoftwareBounds {
            maximum_nodes: 1,
            ..exact
        },
        SelectedSoftwareBounds {
            maximum_offers: 1,
            ..exact
        },
        SelectedSoftwareBounds {
            maximum_image_bytes: max_image - 1,
            ..exact
        },
        SelectedSoftwareBounds {
            maximum_expanded_offer_bytes: max_expanded - 1,
            ..exact
        },
        SelectedSoftwareBounds {
            maximum_total_image_bytes: total_image - 1,
            ..exact
        },
        SelectedSoftwareBounds {
            maximum_total_expanded_bytes: total_expanded - 1,
            ..exact
        },
    ] {
        assert!(prepare_selected_software(&source, &selected, short).is_err());
    }
    assert!(prepare_selected_software(
        &source,
        &[],
        SelectedSoftwareBounds {
            maximum_offers: 0,
            maximum_total_image_bytes: 0,
            maximum_total_expanded_bytes: 0,
            ..bounds()
        }
    )
    .unwrap()
    .is_empty());
}
#[test]
fn direct_image_ceiling_and_invalid_contract_refusals_preserve_current_wire_profile() {
    let (_, offers) = fixture();
    let offer = &offers[0];
    let expanded = serde_json::to_vec(offer).unwrap().len();
    let image = generate_capability_offer_image(
        offer,
        CapabilityOfferImageBounds {
            maximum_expanded_bytes: expanded,
            maximum_image_bytes: 32768,
        },
    )
    .unwrap();
    assert_eq!(
        generate_capability_offer_image(
            offer,
            CapabilityOfferImageBounds {
                maximum_expanded_bytes: expanded,
                maximum_image_bytes: image.len()
            }
        )
        .unwrap(),
        image
    );
    for b in [
        CapabilityOfferImageBounds {
            maximum_expanded_bytes: expanded - 1,
            maximum_image_bytes: image.len(),
        },
        CapabilityOfferImageBounds {
            maximum_expanded_bytes: expanded,
            maximum_image_bytes: image.len() - 1,
        },
    ] {
        assert_eq!(
            generate_capability_offer_image(offer, b),
            Err(CapabilityOfferImageError::Bounds)
        );
    }
    let mut invalid = offer.clone();
    invalid.kind_id = "".into();
    assert_eq!(
        generate_capability_offer_image(
            &invalid,
            CapabilityOfferImageBounds {
                maximum_expanded_bytes: 32768,
                maximum_image_bytes: 32768
            }
        ),
        Err(CapabilityOfferImageError::Contract)
    );
}

#[test]
fn malformed_state_retention_is_rejected_even_when_the_kind_contract_matches() {
    let (source, offers) = fixture();
    let mut changed = offers[0].clone();
    // The ordinary public mutability boundary can carry a foreign retention
    // claim. Image generation must apply the same validation as Wire decoding.
    changed.kind_id = c::STATE_VALUE_KIND.into();
    let mut changed = changed
        .with_state_retention(c::StateRetentionSupport {
            maximum_lifetime: c::StateLifetime::Body,
        })
        .unwrap();
    changed.kind_id = offers[0].kind_id.clone();
    assert!(changed.validate_constructed_semantic_contract().is_ok());
    assert!(changed.validate_state_retention().is_err());
    assert_eq!(
        generate_capability_offer_image(
            &changed,
            CapabilityOfferImageBounds {
                maximum_expanded_bytes: 32768,
                maximum_image_bytes: 32768,
            }
        ),
        Err(CapabilityOfferImageError::Contract)
    );
    let selected = [SelectedSoftwareOffer {
        node: 0,
        offer: &changed,
        configuration: &source.gears[0].configuration,
    }];
    assert!(prepare_selected_software(&source, &selected, bounds())
        .err()
        .unwrap()
        .contains("retention"));
}
