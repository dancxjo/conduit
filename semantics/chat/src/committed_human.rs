//! Locate the semantic row for late, independently admitted turn evidence.
use crate::{ChatStateRefusal, CHAT_MESSAGE_AUTHOR_PROPERTY, CHAT_REPLY_SEGMENT_PROPERTY};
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
        let mut human = false;
        let mut cited = false;
        for field in face.properties.iter().filter(|f| f.subject == row.identity) {
            match field.name.as_str() {
                CHAT_MESSAGE_AUTHOR_PROPERTY
                    if !human
                        && matches!(&field.value,FacePropertyValue::Identity(author) if author=="chat/author/human") =>
                {
                    human = true
                }
                CHAT_COMMITTED_HUMAN_TURN_PROPERTY if !cited => cited = true,
                CHAT_MESSAGE_AUTHOR_PROPERTY
                | CHAT_COMMITTED_HUMAN_TURN_PROPERTY
                | CHAT_REPLY_SEGMENT_PROPERTY => return Err(InvalidFace),
                _ => {}
            }
        }
        if !human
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
