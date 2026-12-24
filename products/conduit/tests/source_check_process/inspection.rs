//! Feed the selected IMAGE's delivered reply to the read-only Patchbay view.
use super::*;
use patchbay_application::{PatchbayApplicationPort, SourceInspectionRefusal as Refusal};

fn hello() -> ExpandedAuthoringPlot {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profiles).unwrap();
    let source = include_str!("../../../../plots/hello/main.conduit");
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    expand_canonical_plot_for_authoring(&checked, "hello", &profiles).unwrap()
}

pub(super) fn inspect(
    plan: &BodyPlan,
    checker: &ExpandedAuthoringPlot,
    owner: &mut SourceCheckProjection,
    request: &SourceCheckRequest,
    delivered: &[u8],
    outcome: CheckOutcome,
) {
    let original = &plan.plots[0].plan.plan_id;
    let mut port =
        PatchbayApplicationPort::open(&checker.expanded, original.clone(), plan.plan_id.clone())
            .unwrap()
            .with_prepared_graph_capacity(2)
            .unwrap();
    let candidate = hello();
    // This fixture models a separate inspector. The checker ran in the
    // selected IMAGE. No inspector or candidate Play is started by this test.
    let face = |port: &PatchbayApplicationPort| {
        port.face_fragment(
            conduit_face::FaceContributionBasis {
                checked_plot_id: "fixture/patchbay-inspector".into(),
                plan_id: "fixture/patchbay-inspector-plan".into(),
                active_play_id: "fixture/patchbay-inspector-play".into(),
                required_interaction_context: None,
            },
            &plan.body_id,
            false,
        )
        .unwrap()
    };
    let before = face(&port);
    let mut append = |request: &SourceCheckRequest, packet: &[u8], plot: &ExpandedAuthoringPlot| {
        port.append_checked_reply(owner, request, packet, plot, &plan.plan_id)
    };
    let mut stale = request.clone();
    stale.snapshot.generation += 1;
    assert!(matches!(
        append(&stale, delivered, &candidate),
        Err(Refusal::Owner(SourceCheckRefusal::StaleSource))
    ));
    let mut corrupt = delivered.to_vec();
    *corrupt.last_mut().unwrap() ^= 1;
    assert!(matches!(
        append(request, &corrupt, &candidate),
        Err(Refusal::ReplyMismatch)
    ));
    if outcome == CheckOutcome::Rejected {
        assert!(matches!(
            append(request, delivered, &candidate),
            Err(Refusal::NoExpandedCandidate)
        ));
        assert_eq!(face(&port), before);
        return;
    }
    assert!(matches!(
        append(request, delivered, checker),
        Err(Refusal::ForeignGraph)
    ));
    let mut altered = candidate.clone();
    altered.expanded.gears.clear();
    assert!(matches!(
        append(request, delivered, &altered),
        Err(Refusal::ForeignGraph)
    ));
    assert_eq!(face(&port), before);
    let index = port
        .append_checked_reply(owner, request, delivered, &candidate, &plan.plan_id)
        .unwrap();
    assert_eq!(port.selected_plan_id(), Some(original));
    port.select_prepared_plot(index).unwrap();
    assert_eq!(
        port.selected_graph().unwrap().checked_plot_id,
        candidate.expanded.checked_plot_id
    );
    assert_eq!(port.selected_plan_id(), None);
    assert_eq!(port.plan_id(), original);
    let fragment = face(&port);
    let subject = format!("plot/{}", candidate.expanded.checked_plot_id.as_str());
    for name in ["inspected-plan-present", "inspected-play-present"] {
        assert!(fragment.properties.iter().any(|p| p.subject == subject
            && p.name == name
            && p.value == conduit_face::FacePropertyValue::Flag(false)));
    }
    assert!(!fragment
        .properties
        .iter()
        .any(|p| p.subject == subject && p.name == "observed-plan-id"));
    assert!(!fragment
        .actions
        .iter()
        .any(|action| action.identity == patchbay_application::EDIT_CURRENT_ACTION_ID));
}
