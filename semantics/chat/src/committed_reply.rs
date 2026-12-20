//! Shared Chat Face custody of committed Body text, before Mask effects.

use alloc::{format, string::String, vec::Vec};
use conduit_core::CheckedValueContract;
use conduit_face::{Face, FaceProperty, FacePropertyValue, FaceRelationshipKind};
use conduit_plot::rust_binding::NativeRustBinding;

use crate::{BodyChatReplySegment, ChatStateRefusal};

pub const CHAT_MESSAGE_AUTHOR_PROPERTY: &str = "chat/author";
pub const CHAT_REPLY_SEGMENT_PROPERTY: &str = "chat/committed-reply";
const MAXIMUM_REPLY_SEGMENT_WIRE_BYTES: u32 = conduit_face::MAX_FACE_VALUE_BYTES;

pub(crate) fn reply_segment_subject(segment: &BodyChatReplySegment) -> String {
    format!("chat/reply/{}/{}", segment.turn(), segment.index())
}

fn segment_contract() -> Result<CheckedValueContract, ChatStateRefusal> {
    let kind = BodyChatReplySegment::semantic_type()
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

pub(crate) fn committed_reply_property(
    subject: &str,
    segment: &BodyChatReplySegment,
) -> Result<FaceProperty, ChatStateRefusal> {
    let bytes = segment
        .clone()
        .encode()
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
        let segment =
            BodyChatReplySegment::decode(bytes).map_err(|_| ChatStateRefusal::InvalidFace)?;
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
            || !face.text.iter()
                .filter(|item| item.subject == property.subject)
                .map(|item| &item.text)
                .eq([segment.text()])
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
