use conduit_face::{FaceInteraction, FaceInteractionRefusal, UTF8_TEXT_VALUE_KIND};

use crate::{CHAT_MESSAGE_INPUT, CHAT_MESSAGE_TARGET, MAXIMUM_CHAT_MESSAGE_BYTES};

/// Extract a message from an already admitted Chat interaction.
/// The caller supplies current Face and Show admission and tracks delivery.
pub fn chat_interaction_message<'a>(
    interaction: &'a FaceInteraction,
    action: &str,
    maximum_bytes: u32,
) -> Result<&'a [u8], FaceInteractionRefusal> {
    if interaction.action_id != action {
        return Err(FaceInteractionRefusal::UnknownAction);
    }
    if interaction.target != CHAT_MESSAGE_TARGET {
        return Err(FaceInteractionRefusal::WrongTarget);
    }
    let [argument] = interaction.arguments.as_slice() else {
        return Err(if interaction.arguments.is_empty() {
            FaceInteractionRefusal::MissingArgument
        } else {
            FaceInteractionRefusal::ViolatedConstraint
        });
    };
    if argument.name != CHAT_MESSAGE_INPUT {
        return Err(FaceInteractionRefusal::UnknownArgument);
    }
    if argument.value_kind != UTF8_TEXT_VALUE_KIND {
        return Err(FaceInteractionRefusal::WrongValueKind);
    }
    if argument.value.len() > maximum_bytes.min(MAXIMUM_CHAT_MESSAGE_BYTES) as usize {
        return Err(FaceInteractionRefusal::OversizeValue);
    }
    if argument.value.is_empty() {
        return Err(FaceInteractionRefusal::ViolatedConstraint);
    }
    core::str::from_utf8(&argument.value).map_err(|_| FaceInteractionRefusal::MalformedEncoding)?;
    Ok(&argument.value)
}
