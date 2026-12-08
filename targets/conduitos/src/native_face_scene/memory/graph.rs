//! Additional storage for the native single-aspect Structure reader.
use super::*;
use conduit_face::{
    FaceCursor, FaceRelationshipKind, FaceSubject, MAX_FACE_ID_BYTES, MAX_FACE_TEXT_BYTES,
    NavigationAspect, NavigationPlace, ProjectionMembership,
};

pub(super) fn has_subjects(face: &Face) -> bool {
    face.subjects.iter().any(|subject| is_graph(&subject.role))
}

fn is_graph(role: &FaceRole) -> bool {
    matches!(role, FaceRole::Gear | FaceRole::Port | FaceRole::Cord)
}

pub(super) struct GraphMemory {
    pub detail_items: usize,
    pub detail_bytes: usize,
    pub retained: usize,
    pub preparation: usize,
    pub frame: usize,
}

pub(super) fn census(face: &Face) -> Result<GraphMemory> {
    let mut graph = GraphMemory {
        detail_items: 0,
        detail_bytes: 0,
        retained: 0,
        preparation: 0,
        frame: 0,
    };
    let mut subjects = 0;
    let mut identity_bytes = 0;
    for subject in face
        .subjects
        .iter()
        .filter(|subject| is_graph(&subject.role))
    {
        subjects += 1;
        identity_bytes = add(identity_bytes, subject.identity.len())?;
        graph.detail_items = add(graph.detail_items, 2)?;
        graph.detail_bytes = sum([
            graph.detail_bytes,
            "Port identity: ".len(),
            subject.identity.len(),
            "Name: ".len(),
            subject.name.len(),
        ])?;
        if subject.role == FaceRole::Cord {
            graph.detail_items = add(graph.detail_items, 1)?;
            graph.detail_bytes = add(graph.detail_bytes, 2 * MAX_FACE_ID_BYTES + 32)?;
            for relation in face.relationships.iter().filter(|relation| {
                relation.kind == FaceRelationshipKind::Connects
                    && relation.source == subject.identity
            }) {
                graph.detail_items = add(graph.detail_items, 1)?;
                graph.detail_bytes = sum([
                    graph.detail_bytes,
                    subject.identity.len(),
                    " connects ".len(),
                    relation.target.len(),
                ])?;
            }
        }
    }
    if subjects == 0 {
        return Ok(graph);
    }

    // for_graph builds one Place and one Aspect. No cross-Place follows can
    // occur, and each exact item can have at most one membership.
    let memberships = sum([
        subjects,
        face.properties.len(),
        face.text.len(),
        face.actions.len(),
        face.relationships.len(),
    ])?;
    let owned_ids = face
        .actions
        .iter()
        .try_fold(identity_bytes, |bytes, action| {
            add(bytes, action.identity.len())
        })?;
    let cursor = size_of::<FaceCursor>() + 3 * MAX_FACE_ID_BYTES;
    graph.retained = sum([
        size_of::<NavigationPlace>(),
        size_of::<NavigationAspect>(),
        vector_retained::<String>(subjects)?,
        vector_retained::<ProjectionMembership>(memberships)?,
        identity_bytes,
        owned_ids,
        // Root, navigation/projection IDs and the retained cursor.
        8 * MAX_FACE_ID_BYTES,
        cursor,
    ])?;
    graph.preparation = sum([
        vector_peak::<ProjectionMembership>(memberships)?,
        vector_peak::<&ProjectionMembership>(memberships)?,
        vector_peak::<String>(subjects)?,
        cursor,
    ])?;
    // Diagram drawing may own simultaneous gear, port and Cord reference
    // tables. Paths have four points. Text rewriting and clipping use at
    // most the source name, a Kind identity and the fixed graphics ceiling.
    graph.frame = sum([
        mul(vector_peak::<&FaceSubject>(subjects)?, 3)?,
        4 * size_of::<conduit_face::GraphicsPoint>(),
        mul(
            string_capacity(4 * MAX_FACE_TEXT_BYTES + MAX_FACE_ID_BYTES, 4)?,
            4,
        )?,
        // One local focus operation, its one-entry history and cursor clones.
        5 * cursor,
    ])?;
    Ok(graph)
}
