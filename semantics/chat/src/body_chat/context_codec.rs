//! Canonical Body context validation and encoding.
use super::{BodyChatRefusal, MAXIMUM_BODY_CHAT_CONTEXT_BYTES};
use alloc::vec::Vec;

pub fn encode_body_conversation_context(
    context: &conduit_body::BodyConversationContext,
) -> Result<Vec<u8>, BodyChatRefusal> {
    let mut encoded = Vec::with_capacity(MAXIMUM_BODY_CHAT_CONTEXT_BYTES);
    encode_body_conversation_context_into(context, &mut encoded)?;
    Ok(encoded)
}

pub fn encode_body_conversation_context_into(
    context: &conduit_body::BodyConversationContext,
    encoded: &mut Vec<u8>,
) -> Result<(), BodyChatRefusal> {
    validate_context(context)?;
    if encoded.capacity() < MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
        return Err(BodyChatRefusal::ContextBoundExceeded);
    }
    let replacement = serde_json::to_vec(context).map_err(|_| BodyChatRefusal::Encoding)?;
    if replacement.len() > MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
        return Err(BodyChatRefusal::ContextBoundExceeded);
    }
    encoded.clear();
    encoded.extend_from_slice(&replacement);
    Ok(())
}

pub fn encode_body_conversation_context_slice(
    context: &conduit_body::BodyConversationContext,
    encoded: &mut [u8],
) -> Result<usize, BodyChatRefusal> {
    validate_context(context)?;
    if encoded.len() < MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
        return Err(BodyChatRefusal::ContextBoundExceeded);
    }
    let length = serde_json_core::to_slice(context, encoded)
        .map_err(|_| BodyChatRefusal::ContextBoundExceeded)?;
    super::prompt_encoding::canonicalize_escape_hex(&mut encoded[..length]);
    Ok(length)
}

pub fn decode_body_conversation_context(
    encoded: &[u8],
) -> Result<conduit_body::BodyConversationContext, BodyChatRefusal> {
    if encoded.len() > MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
        return Err(BodyChatRefusal::ContextBoundExceeded);
    }
    let context = serde_json::from_slice(encoded).map_err(|_| BodyChatRefusal::MalformedContext)?;
    validate_context(&context)?;
    if serde_json::to_vec(&context).map_err(|_| BodyChatRefusal::Encoding)? != encoded {
        return Err(BodyChatRefusal::MalformedContext);
    }
    Ok(context)
}

pub(super) fn validate_context(
    context: &conduit_body::BodyConversationContext,
) -> Result<(), BodyChatRefusal> {
    if context.schema != "conduit.body/conversation-context-value@2" {
        return Err(BodyChatRefusal::WrongContextSchema);
    }
    if context.basis.body_id != context.body_id
        || context.basis.wake_id != context.wake_id
        || context.basis.wake_sequence != context.wake_sequence
    {
        return Err(BodyChatRefusal::MalformedContext);
    }
    if context.display_name.is_empty()
        || context.display_name.len() > conduit_body::MAXIMUM_BODY_DISPLAY_NAME_BYTES
        || context.hosts.len() > conduit_body::MAXIMUM_CONVERSATION_HOSTS
        || context.active_plots.len() > conduit_body::MAXIMUM_CONVERSATION_PLOTS
        || context.lines.len() > conduit_body::MAXIMUM_CONVERSATION_LINES
        || context.recent_sign_ids.len() > conduit_body::MAXIMUM_CONVERSATION_SIGNS
        || context.lines.iter().any(|line| line.line_id.is_empty())
    {
        return Err(BodyChatRefusal::MalformedContext);
    }
    Ok(())
}
