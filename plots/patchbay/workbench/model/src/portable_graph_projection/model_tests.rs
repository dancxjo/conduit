//! A synthetic Back advertises checkpoint metadata against real checked Source.
//! No inference or model admission is claimed by this projection test.
use super::super::plan_test_support::projected_property_names;
use super::*;
use conduit_ai::{
    imported_back_admission::ImportedCheckpointIdentity, imported_onnx::ImportedPortBinding,
    model_infer_catalog::*,
};
use conduit_core::*;
use conduit_face::{FaceAspect, FacePropertyValue};
use conduit_plot::{ProfileCatalog, StartupCatalog};

fn fixture(mapping: bool) -> (conduit_plot::ExpandedCanonicalPlot, Plan) {
    let source =
        include_str!("../../../../../../targets/std/tests/fixtures/model-multi-linear.conduit");
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    install_model_infer_catalog(&mut startup, &mut profiles).unwrap();
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(source), &startup)
            .unwrap();
    let expanded =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "linear-model", &profiles)
            .unwrap()
            .expanded;
    let signature = configured_model_signature(&expanded.gears[0].configuration).unwrap();
    let mut offer = BackOfferBuilder::new(
        model_infer_contract().unwrap(),
        Back {
            capability_id: "proof/infer".into(),
            execution_profile_id: "proof/profile".into(),
            implementation_id: "proof/adapter".into(),
            artifact_id: "proof/artifact".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build();
    let ConfigurationValue::Structured(property) = signature_configuration(&signature).unwrap()
    else {
        panic!()
    };
    offer.realization_properties.push(property);
    if mapping {
        let bind = |port: &str, name: &str| ImportedPortBinding {
            semantic_port: port.into(),
            graph_name: name.into(),
        };
        let metadata = ImportedModelInspection {
            checkpoint: ImportedCheckpointIdentity {
                graph: [1; 32],
                sidecar: [2; 32],
                signature: signature.semantic_digest().unwrap(),
                descriptor: [3; 32],
            },
            graph_name: "tiny-add-sub".into(),
            inputs: vec![bind("left", "x"), bind("right", "y")],
            outputs: vec![bind("upper", "sum"), bind("lower", "difference")],
            implementation_identity: "proof/adapter".into(),
            adapter_artifact_identity: "proof/artifact".into(),
            execution_profile: "proof/profile".into(),
            back_profile_identity: "proof/reviewed".into(),
            admission_identity: [4; 32],
        };
        offer
            .realization_properties
            .push(metadata.to_property().unwrap());
    }
    let hosts = [HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: "host/inference".into(),
        boot_id: "boot/inference".into(),
        offer_generation: OfferGeneration(1),
        profile: "host/inference@1".into(),
        bases: vec![],
        resources: vec![],
        capabilities: vec![offer],
        planner_capabilities: vec![],
    }];
    let placements = conduit_planner::default_expanded_placements(&expanded, &hosts).unwrap();
    let plan = conduit_planner::plan_expanded_canonical(
        &expanded,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
    )
    .unwrap();
    (expanded, plan)
}

#[test]
fn selected_model_correspondence_reaches_only_plan_navigation() {
    let (expanded, plan) = fixture(true);
    let facts = projected_property_names(&expanded, &plan, FaceAspect::Plan);
    let texts = |key: &str| {
        facts
            .iter()
            .filter_map(|(name, value)| match value {
                FacePropertyValue::Text(t) if name == key => Some(t.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(texts("inference-graph"), ["tiny-add-sub"]);
    let inputs = texts("inference-input");
    assert_eq!(inputs.len(), 2);
    assert!(
        inputs[0].contains("port=\"left\" graph=\"x\"")
            && inputs[0].contains("shape=[1] max=4 bytes"),
        "{inputs:?}"
    );
    assert!(inputs[1].contains("port=\"right\" graph=\"y\""));
    let outputs = texts("inference-output");
    assert_eq!(outputs.len(), 2);
    assert!(outputs[0].contains("port=\"upper\" graph=\"sum\""));
    assert!(outputs[1].contains("port=\"lower\" graph=\"difference\""));
    assert!(facts.contains(&(
        "inference-graph-id".into(),
        FacePropertyValue::Identity("01".repeat(32))
    )));
    assert!(
        !projected_property_names(&expanded, &plan, FaceAspect::Structure)
            .iter()
            .any(|(n, _)| n.starts_with("inference-"))
    );
}

#[test]
fn generic_model_does_not_invent_an_import_or_map() {
    let (expanded, plan) = fixture(false);
    let facts = projected_property_names(&expanded, &plan, FaceAspect::Plan);
    assert!(facts.iter().any(|(n, _)| n == "inference-signature"));
    assert!(!facts.iter().any(|(n, v)| n == "inference-graph"
        || matches!(v,FacePropertyValue::Text(t) if t.contains("graph="))));
}

#[test]
fn mismatched_back_cannot_claim_the_checkpoint_correspondence() {
    let (_, plan) = fixture(true);
    let mut selected = plan.fragments[0].placements[0].clone();
    selected.artifact_id = "other/adapter".into();
    let mut content = ContentBuilder::new();
    append(&mut content, "selected", &selected);
    assert!(content
        .properties
        .iter()
        .any(|p| p.name == "inference-status"
            && p.value == FacePropertyValue::Text("invalid checkpoint correspondence".into())));
    assert!(!content.properties.iter().any(|p| matches!(
        p.name.as_str(),
        "inference-graph" | "inference-graph-id" | "inference-input" | "inference-output"
    )));
}

#[test]
fn linear_mask_renders_correspondence_only_in_plan() {
    let (expanded, plan) = fixture(true);
    let render = |aspect| {
        let (face, nav, cursor) =
            super::super::plan_test_support::focused_gear(&expanded, &plan, aspect);
        conduit_face::render_linear_navigation(&face, &nav.navigation, &nav.projection, &cursor)
            .unwrap()
            .lines
    };
    let lines = render(FaceAspect::Plan);
    for fields in [
        &["inference-input", "left", "graph=", "max=4 bytes"][..],
        &["inference-output", "lower", "difference"],
        &["inference-back-profile", "proof/reviewed"],
        &["inference-graph-id", &"01".repeat(32)],
        &["inference-signature-id"],
    ] {
        assert!(
            lines
                .iter()
                .any(|line| fields.iter().all(|field| line.contains(*field))),
            "{fields:?} missing from {lines:?}"
        );
    }
    assert!(!render(FaceAspect::Structure)
        .iter()
        .any(|line| line.contains("inference-")));
}

#[path = "executed_model_tests.rs"]
mod executed;
