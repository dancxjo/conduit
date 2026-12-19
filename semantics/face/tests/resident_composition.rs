use conduit_body::{Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, ResidentPlot};
use conduit_core::{seal_plan, PlotIdentity};
use conduit_face::{
    BodyFace, FaceContext, FaceContribution, FaceContributionBasis, FaceContributionRole,
    FaceFocus, FaceFragment, FaceNames, FacePropertyValue, FaceRefusal, FaceRole, FaceSubject,
};

#[test]
fn distinct_resident_routes_share_one_play_without_merging_provenance() {
    let chat = ResidentPlot::new("source/chat".into(), "checked/chat".into());
    let clock = ResidentPlot::new("source/clock".into(), "checked/clock".into());
    let body = Body::born(
        chat.source_document_id.clone(),
        chat.checked_plot_id.clone(),
        1,
        "sign/born".into(),
    )
    .unwrap()
    .admit_plot(clock.clone(), "sign/admit-clock".into())
    .unwrap();
    let (body, wake) = body.wake(2, "sign/wake".into()).unwrap();
    let plans = [chat.clone(), clock.clone()]
        .into_iter()
        .map(|plot| BodyPlotPlan {
            plan: seal_plan(
                PlotIdentity {
                    source_document_id: plot.source_document_id.clone(),
                    checked_plot_id: plot.checked_plot_id.clone(),
                    expanded_plot_id: format!("expanded/{}", plot.checked_plot_id.as_str()).into(),
                },
                vec![],
            ),
            plot,
        })
        .collect();
    let plan = BodyPlan::seal(&wake, plans).unwrap();
    let play = BodyPlayIdentity::bind(&plan, 3);
    let wake = wake
        .body_plan_ready(&plan, "sign/plan".into())
        .unwrap()
        .body_play_started(&plan, &play, "sign/play".into())
        .unwrap();

    let make = |plot: &ResidentPlot, role, name: &str| {
        FaceContribution::from_face(
            role,
            FaceFragment {
                basis: FaceContributionBasis {
                    checked_plot_id: plot.checked_plot_id.clone(),
                    plan_id: plan.plan_id.clone(),
                    active_play_id: play.active_play_id.clone(),
                    required_interaction_context: None,
                },
                subjects: vec![FaceSubject {
                    identity: name.into(),
                    role: FaceRole::Item,
                    name: name.into(),
                }],
                relationships: vec![],
                composition: vec![],
                properties: vec![],
                text: vec![],
                actions: vec![],
                disclosures: vec![],
                temporal_references: vec![],
                temporal_facts: vec![],
            },
        )
    };
    let chat = make(&chat, FaceContributionRole::Inspection, "chat");
    let clock = make(&clock, FaceContributionRole::Transient, "clock");
    let routes = [&chat.face.basis, &clock.face.basis];
    let project = |parts, routes: &[&FaceContributionBasis]| {
        BodyFace::project_with_inspection_routes(
            &body,
            &wake,
            &plan,
            1,
            FaceContext::Inspection(chat.checked_plot_id.clone()),
            FaceFocus::Body,
            parts,
            FaceNames::default(),
            routes,
        )
    };
    let face = project(vec![chat.clone(), clock.clone()], &routes).unwrap();
    assert_eq!(
        face,
        project(vec![clock.clone(), chat.clone()], &routes).unwrap()
    );
    for key in ["checked/chat", "checked/clock"] {
        assert!(face.face.properties.iter().any(|property| {
            property.subject.starts_with("contribution/")
                && property.name == "checked-plot-id"
                && property.value == FacePropertyValue::Identity(key.into())
        }));
    }
    assert_eq!(
        project(vec![chat.clone(), clock.clone()], &routes[..1]).unwrap_err(),
        FaceRefusal::DuplicatePlay
    );
    let mut duplicate = chat.clone();
    duplicate.role = FaceContributionRole::Transient;
    assert_eq!(
        project(vec![chat.clone(), duplicate], &routes).unwrap_err(),
        FaceRefusal::DuplicatePlay
    );
}
