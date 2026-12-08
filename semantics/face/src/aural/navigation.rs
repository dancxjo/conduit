//! Speak the same admitted cursor projection used by a linear reader.
use super::{plan_face_utterances, FaceUtterancePlan, FaceUtterancePlanError, UtteranceBuilder};
use crate::{
    Face, FaceCursor, FaceNavigation, FaceProjection, FaceUtteranceProvenance, ProjectionItem,
    ProjectionRefusal,
};

#[derive(Debug)]
pub enum NavigationUtteranceError {
    Projection(ProjectionRefusal),
    Wording(FaceUtterancePlanError),
}

/// Prepare exact wording for one checked Place, Aspect, focus and depth.
/// Action wording and its arguments retain their original Face provenance.
pub fn plan_navigation_utterances(
    face: &Face,
    navigation: &FaceNavigation,
    projection: &FaceProjection,
    cursor: &FaceCursor,
) -> Result<FaceUtterancePlan, NavigationUtteranceError> {
    let projected = projection
        .project(face, navigation, cursor)
        .map_err(NavigationUtteranceError::Projection)?;
    let utterances = plan_face_utterances(face).map_err(NavigationUtteranceError::Wording)?;
    let mut builder = UtteranceBuilder::new(face);
    for clause in utterances.clauses {
        if projected
            .items
            .iter()
            .any(|membership| matches_item(face, &membership.item, &clause.provenance))
        {
            builder
                .push(clause)
                .map_err(NavigationUtteranceError::Wording)?;
        }
    }
    Ok(builder.finish())
}

fn matches_item(face: &Face, item: &ProjectionItem, source: &FaceUtteranceProvenance) -> bool {
    match (item, source) {
        (ProjectionItem::Subject(id), FaceUtteranceProvenance::Subject(value)) => {
            id == value.identity()
        }
        (ProjectionItem::Relationship(index), FaceUtteranceProvenance::Relationship(value)) => {
            u32::from(*index) == *value.index()
        }
        (ProjectionItem::Composition(index), FaceUtteranceProvenance::Composition(value)) => face
            .composition
            .get(usize::from(*index))
            .is_some_and(|relation| &relation.identity == value.identity()),
        (ProjectionItem::Property(index), FaceUtteranceProvenance::Property(value)) => {
            u32::from(*index) == *value.index()
        }
        (ProjectionItem::Text(index), FaceUtteranceProvenance::Text(value)) => {
            u32::from(*index) == *value.index()
        }
        (ProjectionItem::Action(id), FaceUtteranceProvenance::Action(value)) => {
            id == value.identity()
        }
        (ProjectionItem::Action(id), FaceUtteranceProvenance::ActionArgument(value)) => {
            id == value.action_identity()
        }
        _ => false,
    }
}
