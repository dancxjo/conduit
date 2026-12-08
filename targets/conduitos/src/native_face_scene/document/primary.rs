//! Keep grouping labels and already presented subjects out of the main reader.
use super::*;

/// A complete admitted encounter heading already names this exact Body.
/// Keep all source text, values, actions and Details; remove only its second
/// primary heading. Ambiguous or unfit names have no such header association.
pub(in crate::native_face_scene) fn omit_encounter_heading(
    primary: &mut Vec<Item>,
    face: &Face,
    chrome: &chrome::Chrome,
    scale: u16,
) {
    let Some(body) = chrome.named_body(face, scale) else {
        return;
    };
    primary.retain(|item| {
        !(item.part == layout::NativePart::Content
            && item.role == GraphicsTextRole::Title
            && item.control.is_none()
            && item.text == body.name
            && item
                .subject_index
                .and_then(|index| face.subjects.get(index))
                .is_some_and(|subject| subject.identity == body.identity))
    });
}

/// Subjects already represented by an admitted Picture Frame cover.
pub(super) fn covered_subjects(face: &Face, cover_property: Option<usize>) -> [Option<&str>; 3] {
    let cover_subject = cover_property.map(|index| face.properties[index].subject.as_str());
    let cover_parent = cover_subject.and_then(|image| {
        let contains = |relation: &&conduit_face::FaceRelationship| {
            relation.kind == conduit_face::FaceRelationshipKind::Contains
        };
        face.relationships
            .iter()
            .filter(contains)
            .find(|relation| relation.target == image)
            .filter(|parent| {
                face.relationships
                    .iter()
                    .filter(contains)
                    .all(|relation| relation.source != parent.source || relation.target == image)
            })
            .and_then(|parent| {
                face.subjects.iter().find(|subject| {
                    subject.identity == parent.source
                        && matches!(subject.role, FaceRole::Document | FaceRole::Region)
                })
            })
            .map(|subject| subject.identity.as_str())
    });
    let cover_group =
        cover_parent.and_then(|parent| {
            face.composition
                .iter()
                .find(|relation| {
                    relation.source == parent
                        && relation.kind == conduit_face::FaceCompositionKind::Subordinate
                })
                .map(|relation| relation.target.as_str())
                .filter(|group| {
                    face.subjects.iter().any(|subject| {
                        subject.identity == *group && subject.role == FaceRole::Document
                    }) && face.composition.iter().any(|relation| {
                        relation.target == *group
                            && relation.kind == conduit_face::FaceCompositionKind::Associate
                    }) && !face.text.iter().any(|text| text.subject == *group)
                })
        });
    [cover_subject, cover_parent, cover_group]
}

/// Contribution provenance stays in Details when its photograph is on the cover.
pub(super) fn covered_by_picture(
    face: &Face,
    subject: &conduit_face::FaceSubject,
    covered: &[Option<&str>; 3],
) -> bool {
    let describes_cover = subject.role == FaceRole::Plot
        && !face
            .text
            .iter()
            .any(|text| text.subject == subject.identity)
        && face.relationships.iter().any(|relation| {
            relation.source == subject.identity
                && relation.kind == conduit_face::FaceRelationshipKind::Describes
                && covered[0] == Some(relation.target.as_str())
        });
    (covered.contains(&Some(subject.identity.as_str())) || describes_cover)
        && !face
            .actions
            .iter()
            .any(|action| action.target == subject.identity)
}
