//! Shared Chat Face custody of committed Body text, before Mask effects.

use alloc::{format, string::String, vec::Vec};
use conduit_core::CheckedValueContract;
use conduit_face::{Face, FaceProperty, FacePropertyValue, FaceRelationshipKind};
use conduit_plot::rust_binding::NativeRustBinding;
use sha2::{Digest, Sha256};

use crate::{
    generated::{BodyChatReplyPosition, BodyChatReplyTextDigest},
    BodyChatReplySegment, ChatStateRefusal,
};

pub const CHAT_REPLY_TO_TURN_PROPERTY: &str = "chat/reply-to-turn";
pub const CHAT_MESSAGE_AUTHOR_PROPERTY: &str = "chat/author";
pub const CHAT_REPLY_SEGMENT_PROPERTY: &str = "chat/committed-reply";
pub const CHAT_PENDING_BODY_REPLY_TURN_PROPERTY: &str = "chat/pending-body-reply-turn";
pub const CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY: &str = "chat/closed-body-reply-turn";
const MAXIMUM_REPLY_SEGMENT_WIRE_BYTES: u32 = conduit_face::MAX_FACE_VALUE_BYTES;

pub(crate) fn reply_segment_subject(segment: &BodyChatReplySegment) -> String {
    format!("chat/reply/{}/{}", segment.turn(), segment.index())
}

fn segment_contract() -> Result<CheckedValueContract, ChatStateRefusal> {
    let kind = BodyChatReplyPosition::semantic_type()
        .and_then(|value| {
            value
                .profile()
                .map_err(conduit_plot::rust_binding::NativeBindingRefusal::InvalidValue)
        })
        .map_err(|_| ChatStateRefusal::InvalidFace)?
        .value_kind()
        .clone();
    CheckedValueContract::new(kind, MAXIMUM_REPLY_SEGMENT_WIRE_BYTES, Vec::new())
        .map_err(|_| ChatStateRefusal::InvalidFace)
}

fn text_digest(text: &str) -> Result<BodyChatReplyTextDigest, ChatStateRefusal> {
    BodyChatReplyTextDigest::new(format!("{:x}", Sha256::digest(text.as_bytes())))
        .map_err(|_| ChatStateRefusal::InvalidFace)
}

pub(crate) fn committed_reply_property(
    subject: &str,
    segment: &BodyChatReplySegment,
) -> Result<FaceProperty, ChatStateRefusal> {
    let digest = text_digest(segment.text())?;
    let bytes = BodyChatReplyPosition::new(*segment.index(), digest, *segment.turn())
        .and_then(|position| position.encode())
        .map_err(|_| ChatStateRefusal::InvalidFace)?;
    Ok(FaceProperty {
        subject: subject.into(),
        name: CHAT_REPLY_SEGMENT_PROPERTY.into(),
        value: FacePropertyValue::TypedValue {
            contract: segment_contract()?,
            bytes,
        },
    })
}

/// Read the same bounded committed Body rows available to a graphical renderer.
/// Human text and unrelated Face properties never participate in this projection.
pub fn committed_chat_replies(face: &Face) -> Result<Vec<BodyChatReplySegment>, ChatStateRefusal> {
    let mut segments = Vec::with_capacity(crate::MAXIMUM_CHAT_HISTORY_ITEMS);
    let contract = segment_contract()?;
    for property in face
        .properties
        .iter()
        .filter(|property| property.name == CHAT_REPLY_SEGMENT_PROPERTY)
    {
        let FacePropertyValue::TypedValue {
            contract: declared,
            bytes,
        } = &property.value
        else {
            return Err(ChatStateRefusal::InvalidFace);
        };
        if declared != &contract || bytes.len() > MAXIMUM_REPLY_SEGMENT_WIRE_BYTES as usize {
            return Err(ChatStateRefusal::InvalidFace);
        }
        let position =
            BodyChatReplyPosition::decode(bytes).map_err(|_| ChatStateRefusal::InvalidFace)?;
        let mut rows = face
            .text
            .iter()
            .filter(|item| item.subject == property.subject);
        let visible = rows.next().ok_or(ChatStateRefusal::InvalidFace)?;
        let digest = text_digest(&visible.text)?;
        if rows.next().is_some() || position.text_digest() != &digest {
            return Err(ChatStateRefusal::InvalidFace);
        }
        let segment =
            BodyChatReplySegment::new(*position.index(), visible.text.clone(), *position.turn())
                .map_err(|_| ChatStateRefusal::InvalidFace)?;
        if property.subject != reply_segment_subject(&segment)
            || !face.relationships.iter().any(|edge| {
                edge.kind == FaceRelationshipKind::Contains
                    && edge.source == "chat/history"
                    && edge.target == property.subject
            })
            || !face.properties.iter()
                .filter(|author| author.subject == property.subject && author.name == CHAT_MESSAGE_AUTHOR_PROPERTY)
                .map(|author| matches!(&author.value, FacePropertyValue::Identity(role) if role == "chat/author/body"))
                .eq([true])
        {
            return Err(ChatStateRefusal::InvalidFace);
        }
        if segments.len() == crate::MAXIMUM_CHAT_HISTORY_ITEMS {
            return Err(ChatStateRefusal::InvalidFace);
        }
        segments.push(segment);
    }
    segments.sort_unstable_by_key(|segment| (*segment.turn(), *segment.index()));
    if segments.windows(2).any(|pair| {
        (pair[0].turn() == pair[1].turn() && *pair[0].index() + 1 != *pair[1].index())
            || (pair[0].turn() != pair[1].turn() && *pair[1].index() != 0)
    }) {
        return Err(ChatStateRefusal::ReplyOutOfOrder);
    }
    Ok(segments)
}

/// Project only Body segments citing this exact admitted human turn. The
/// human row may already have left the bounded history. An old uncorrelated
/// reply remains readable as history but cannot answer a new interaction.
pub fn committed_chat_replies_for_turn(
    face: &Face,
    identity: &str,
) -> Result<Vec<BodyChatReplySegment>, ChatStateRefusal> {
    use ChatStateRefusal::InvalidFace;
    crate::interactive_state::validate_turn_identity(identity)?;
    let mut segments = committed_chat_replies(face)?;
    let mut selected = None;
    let mut previous = None;
    for segment in &segments {
        let subject = reply_segment_subject(segment);
        let mut citations = face
            .properties
            .iter()
            .filter(|p| p.subject == subject && p.name == CHAT_REPLY_TO_TURN_PROPERTY);
        let citation = match citations.next().map(|p| &p.value) {
            None => None,
            Some(FacePropertyValue::Identity(id)) => {
                crate::interactive_state::validate_turn_identity(id).map_err(|_| InvalidFace)?;
                Some(id.as_str())
            }
            _ => return Err(InvalidFace),
        };
        let turn = *segment.turn();
        if citations.next().is_some()
            || matches!(previous, Some((prior, value)) if prior == turn && value != citation)
        {
            return Err(InvalidFace);
        }
        previous = Some((turn, citation));
        if citation == Some(identity) && selected.replace(turn).is_some_and(|prior| prior != turn) {
            return Err(InvalidFace);
        }
    }
    segments.retain(|segment| Some(*segment.turn()) == selected);
    Ok(segments)
}

/// The current human turn survives eviction of its row from bounded history.
/// Neither phase establishes playback, audibility or model availability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatReplyState<'a> {
    Pending(&'a str),
    Closed(&'a str),
}

pub(crate) fn reply_state_property(identity: &str, closed: bool) -> FaceProperty {
    FaceProperty {
        subject: "chat/history".into(),
        name: if closed {
            CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY
        } else {
            CHAT_PENDING_BODY_REPLY_TURN_PROPERTY
        }
        .into(),
        value: FacePropertyValue::Identity(identity.into()),
    }
}

pub fn chat_reply_state(face: &Face) -> Result<Option<ChatReplyState<'_>>, ChatStateRefusal> {
    use ChatStateRefusal::InvalidFace;
    let mut marks = face.properties.iter().filter(|p| {
        matches!(
            p.name.as_str(),
            CHAT_PENDING_BODY_REPLY_TURN_PROPERTY | CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY
        )
    });
    let Some(mark) = marks.next() else {
        return Ok(None);
    };
    let FacePropertyValue::Identity(identity) = &mark.value else {
        return Err(InvalidFace);
    };
    if mark.subject != "chat/history" || marks.next().is_some() {
        return Err(InvalidFace);
    }
    crate::interactive_state::validate_turn_identity(identity).map_err(|_| InvalidFace)?;
    Ok(Some(if mark.name == CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY {
        ChatReplyState::Closed(identity)
    } else {
        ChatReplyState::Pending(identity)
    }))
}

pub fn closed_chat_reply_turn(face: &Face) -> Result<Option<&str>, ChatStateRefusal> {
    Ok(match chat_reply_state(face)? {
        Some(ChatReplyState::Closed(turn)) => Some(turn),
        _ => None,
    })
}
