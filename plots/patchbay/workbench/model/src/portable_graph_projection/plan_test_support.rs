use crate::{portable_projection::ContentBuilder, PatchbayGraph};
use conduit_face::{
    Face, FaceAspect, FaceBasis, FaceDepth, FacePlace, FacePropertyValue, FaceRole, ProjectionItem,
};
use patchbay_application::PatchbayNavigationProjection;

pub(crate) fn focused_gear(
    expanded: &conduit_plot::ExpandedCanonicalPlot,
    plan: &conduit_core::Plan,
    aspect: FaceAspect,
) -> (Face, PatchbayNavigationProjection, conduit_face::FaceCursor) {
    let graph = PatchbayGraph::from_expanded(expanded).unwrap();
    let mut content = ContentBuilder::new();
    let body_subject =
        content.subject_with_identity("body/plan-inspection", FaceRole::Body, "Inspection Body");
    let plot = content.subject_with_identity(
        format!("plot/{}", plan.checked_plot_id.as_str()),
        FaceRole::Plot,
        "Inspected Plot",
    );
    content.contains(&body_subject, &plot);
    crate::portable_graph_projection::append_exact_graph(
        &plot,
        &graph,
        Some(
            &crate::PlanDocument::from_plan(
                crate::PatchbayRequestId::new("gear/face").unwrap(),
                plan,
            )
            .unwrap(),
        ),
        None,
        &mut content,
    );
    let body = conduit_body::Body::born(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
        1,
        "sign/plan-inspection-born".into(),
    )
    .unwrap();
    let face = Face::new(
        1,
        FaceBasis {
            body_id: Some(body.body_id),
            wake_id: None,
            source_document_id: Some(plan.source_document_id.clone()),
            checked_plot_id: Some(plan.checked_plot_id.clone()),
            expanded_plot_id: Some(plan.expanded_plot_id.clone()),
            plan_id: Some(plan.plan_id.clone()),
            active_play_id: None,
            sign_ids: Vec::new(),
        },
        content.subjects,
        content.relationships,
        content.properties,
        content.text,
    )
    .unwrap();
    let navigation = PatchbayNavigationProjection::for_embodied(&face).unwrap();
    let gear = face
        .subjects
        .iter()
        .find(|subject| subject.role == FaceRole::Gear)
        .unwrap();
    let mut cursor = navigation.cursor.clone();
    cursor.place = FacePlace::Program;
    cursor.aspect = aspect;
    cursor.focus = Some(gear.identity.clone());
    cursor.depth = FaceDepth::Exact;
    (face, navigation, cursor)
}

pub(crate) fn projected_property_names(
    expanded: &conduit_plot::ExpandedCanonicalPlot,
    plan: &conduit_core::Plan,
    aspect: FaceAspect,
) -> Vec<(String, FacePropertyValue)> {
    let (face, navigation, cursor) = focused_gear(expanded, plan, aspect);
    navigation
        .projection
        .project(&face, &navigation.navigation, &cursor)
        .unwrap()
        .items
        .iter()
        .filter_map(|membership| match membership.item {
            ProjectionItem::Property(index) => {
                let property = &face.properties[usize::from(index)];
                (Some(&property.subject) == cursor.focus.as_ref())
                    .then(|| (property.name.clone(), property.value.clone()))
            }
            _ => None,
        })
        .collect()
}
