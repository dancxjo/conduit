//! Locate the semantic row for late, independently admitted turn evidence.
use crate::{
    ChatStateRefusal, CHAT_MESSAGE_AUTHOR_PROPERTY, CHAT_REPLY_SEGMENT_PROPERTY,
    CHAT_REPLY_TO_TURN_PROPERTY,
};
use conduit_face::{Face, FacePropertyValue, FaceRelationshipKind, FaceRole, FaceSubject};

pub const CHAT_COMMITTED_HUMAN_TURN_PROPERTY: &str = "chat/committed-human-turn";

/// Resolve only within the supplied current Chat Face. The owner must already
/// have checked its basis and the evidence's capture and utterance lineage.
/// Absence (including eviction) is normal. A citation on a reply never
/// substitutes for an absent human row. This lookup grants no disclosure.
pub fn committed_human_subject<'a>(
    face: &'a Face,
    turn: &str,
) -> Result<Option<&'a FaceSubject>, ChatStateRefusal> {
    use ChatStateRefusal::InvalidFace;
    crate::interactive_state::validate_turn_identity(turn)?;
    face.validate().map_err(|_| InvalidFace)?;
    let mut found = None;
    for property in face
        .properties
        .iter()
        .filter(|p| p.name == CHAT_COMMITTED_HUMAN_TURN_PROPERTY)
    {
        let FacePropertyValue::Identity(id) = &property.value else {
            return Err(InvalidFace);
        };
        crate::interactive_state::validate_turn_identity(id).map_err(|_| InvalidFace)?;
        if id != turn {
            continue;
        }
        let row = face
            .subjects
            .iter()
            .find(|row| row.identity == property.subject)
            .ok_or(InvalidFace)?;
        let row_fields = || face.properties.iter().filter(|f| f.subject == row.identity);
        let mut authors = row_fields().filter(|f| f.name == CHAT_MESSAGE_AUTHOR_PROPERTY);
        if !matches!(authors.next().map(|f| &f.value), Some(FacePropertyValue::Identity(role)) if role == "chat/author/human")
            || authors.next().is_some()
            || row_fields()
                .filter(|f| f.name == CHAT_COMMITTED_HUMAN_TURN_PROPERTY)
                .count()
                != 1
            || row_fields().any(|f| {
                matches!(
                    f.name.as_str(),
                    CHAT_REPLY_SEGMENT_PROPERTY | CHAT_REPLY_TO_TURN_PROPERTY
                )
            })
            || found.is_some()
            || row.role != FaceRole::Item
            || face
                .text
                .iter()
                .filter(|t| t.subject == row.identity)
                .count()
                != 1
            || !face.relationships.iter().any(|edge| {
                edge.kind == FaceRelationshipKind::Contains
                    && edge.source == "chat/history"
                    && edge.target == row.identity
            })
        {
            return Err(InvalidFace);
        }
        found = Some(row);
    }
    Ok(found)
}

/// Prepare a separate private view from the original committed Chat Face.
/// The admitting owner supplies a freshly authorized label for this exact
/// Face and turn, after checking source lineage and current disclosure policy.
/// Never feed a previous private view back as the shared source. On absence,
/// refusal or withdrawal discard the private view. On an existing surface,
/// use [prepare_shared_chat_successor] to advance past the private revision.
/// Its actions and Shows remain bound to their own distinct Face identities.
pub fn prepare_private_human_face(
    shared: &Face,
    expected: &conduit_face::FaceContentId,
    turn: &str,
    approved_label: Option<&str>,
    revision: u64,
) -> Result<Option<Face>, ChatStateRefusal> {
    use ChatStateRefusal::InvalidFace;
    let Some(label) = approved_label else {
        return Ok(None);
    };
    if &shared.identity != expected
        || revision <= shared.revision
        || label.len() > conduit_face::MAX_FACE_TEXT_BYTES
        || label.trim().is_empty()
        || label.chars().any(char::is_control)
    {
        return Err(InvalidFace);
    }
    let Some(target) = committed_human_subject(shared, turn)? else {
        return Ok(None);
    };
    let mut private = shared.clone();
    let row = private
        .subjects
        .iter_mut()
        .find(|s| s.identity == target.identity)
        .ok_or(InvalidFace)?;
    row.name = label.into();
    private.revision = revision;
    private.reseal_prepared().map_err(|_| InvalidFace)?;
    Ok(Some(private))
}

/// Return to the owner's current shared Chat content on a surface that has
/// already shown a newer private revision. Only the owner can identify the
/// canonical shared source and the surface's last revision. Never derive the
/// replacement from a previously named view. A refused or failed replacement
/// is not evidence that private pixels have been cleared.
pub fn prepare_shared_chat_successor(
    shared: &Face,
    expected: &conduit_face::FaceContentId,
    last_surface_revision: u64,
) -> Result<Face, ChatStateRefusal> {
    use ChatStateRefusal::InvalidFace;
    if &shared.identity != expected {
        return Err(InvalidFace);
    }
    shared.validate().map_err(|_| InvalidFace)?;
    let mut next = shared.clone();
    if next.revision <= last_surface_revision {
        next.revision = last_surface_revision.checked_add(1).ok_or(InvalidFace)?;
        next.reseal_prepared().map_err(|_| InvalidFace)?;
    }
    Ok(next)
}
