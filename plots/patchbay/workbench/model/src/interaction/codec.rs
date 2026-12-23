//! Finite transport encoding for the platform-neutral interaction value.

use super::*;
#[path = "edit_codec.rs"]
mod edit_codec;
use edit_codec::{decode_edit, encode_edit};

impl PatchbayInteractionRequest {
    /// Project an invocation onto the portable semantic-control envelope.
    pub fn control_request(
        &self,
    ) -> Result<Option<patchbay_control::PatchbayControlRequest>, InteractionError> {
        let Self::Invoke {
            request_id,
            invocation,
        } = self
        else {
            return Ok(None);
        };
        patchbay_control::PatchbayControlRequest::new(
            request_id.as_str(),
            invocation.face_id.clone(),
            invocation.face_revision,
            invocation.action_id.clone(),
            invocation.action,
            invocation.target_identity.clone(),
        )
        .map(Some)
        .map_err(|_| InteractionError::InvalidIdentity)
    }

    pub fn select(
        request_id: PatchbayInteractionRequestId,
        subject: &crate::PatchbaySubjectRef,
    ) -> Result<Self, InteractionError> {
        validate_field(&subject.subject_identity)?;
        Ok(Self::Select {
            request_id,
            expanded_plot_id: subject.expanded_plot_id.clone(),
            subject_identity: subject.subject_identity.clone(),
        })
    }

    pub fn invoke(
        request_id: PatchbayInteractionRequestId,
        face: &conduit_face::Face,
        action_id: &str,
    ) -> Result<Self, InteractionError> {
        validate_field(action_id)?;
        let semantic = face
            .actions
            .iter()
            .find(|candidate| candidate.identity == action_id)
            .ok_or(InteractionError::Action(
                conduit_face::FaceActionRefusal::UnknownAction,
            ))?;
        let action =
            action_from_intent(&semantic.intent).ok_or(InteractionError::InvalidIdentity)?;
        validate_field(face.identity.as_str())?;
        validate_field(&semantic.target)?;
        Ok(Self::Invoke {
            request_id,
            invocation: PatchbayInvocation {
                face_id: face.identity.as_str().into(),
                face_revision: face.revision,
                action_id: semantic.identity.clone(),
                action,
                target_identity: semantic.target.clone(),
            },
        })
    }

    pub fn edit(
        request_id: PatchbayInteractionRequestId,
        edit: PatchbayEdit,
    ) -> Result<Self, InteractionError> {
        let (request_id, edit) = super::edit::request_id_and_edit(request_id, edit)?;
        Ok(Self::Edit { request_id, edit })
    }

    pub fn request_id(&self) -> &PatchbayInteractionRequestId {
        match self {
            Self::Select { request_id, .. }
            | Self::Invoke { request_id, .. }
            | Self::Edit { request_id, .. } => request_id,
        }
    }

    pub(super) fn encode(&self) -> Result<Vec<u8>, InteractionError> {
        let mut encoded = Vec::with_capacity(MAX_INTERACTION_VALUE_BYTES as usize);
        encoded.push(2);
        match self {
            Self::Select {
                request_id,
                expanded_plot_id,
                subject_identity,
            } => {
                encoded.push(1);
                push_field(&mut encoded, request_id.as_str())?;
                push_field(&mut encoded, expanded_plot_id.as_str())?;
                push_field(&mut encoded, subject_identity)?;
            }
            Self::Invoke {
                request_id,
                invocation,
            } => {
                encoded.push(2);
                push_field(&mut encoded, request_id.as_str())?;
                push_field(&mut encoded, &invocation.face_id)?;
                encoded.extend_from_slice(&invocation.face_revision.to_le_bytes());
                push_field(&mut encoded, &invocation.action_id)?;
                push_field(&mut encoded, invocation.action.as_str())?;
                push_field(&mut encoded, &invocation.target_identity)?;
            }
            Self::Edit { request_id, edit } => {
                encoded.push(3);
                push_field(&mut encoded, request_id.as_str())?;
                encode_edit(&mut encoded, edit)?;
            }
        }
        if encoded.len() > MAX_INTERACTION_VALUE_BYTES as usize {
            return Err(InteractionError::ValueTooLarge);
        }
        Ok(encoded)
    }

    pub(super) fn decode(encoded: &[u8]) -> Result<Self, InteractionError> {
        if encoded.len() > MAX_INTERACTION_VALUE_BYTES as usize
            || encoded.len() < 2
            || encoded[0] != 2
        {
            return Err(InteractionError::MalformedValue);
        }
        let mut cursor = 2;
        match encoded[1] {
            1 => {
                let request_id =
                    PatchbayInteractionRequestId::new(read_field(encoded, &mut cursor)?)?;
                let second = read_field(encoded, &mut cursor)?;
                let third = read_field(encoded, &mut cursor)?;
                require_end(encoded, cursor)?;
                Ok(Self::Select {
                    request_id,
                    expanded_plot_id: ExpandedPlotId::from(second),
                    subject_identity: third,
                })
            }
            2 => {
                let request_id =
                    PatchbayInteractionRequestId::new(read_field(encoded, &mut cursor)?)?;
                let face_id = read_field(encoded, &mut cursor)?;
                let face_revision = read_u64(encoded, &mut cursor)?;
                let action_id = read_field(encoded, &mut cursor)?;
                let action = read_field(encoded, &mut cursor)?;
                let target_identity = read_field(encoded, &mut cursor)?;
                require_end(encoded, cursor)?;
                Ok(Self::Invoke {
                    request_id,
                    invocation: PatchbayInvocation {
                        face_id,
                        face_revision,
                        action_id,
                        action: PatchbayAction::from_name(&action)
                            .ok_or(InteractionError::MalformedValue)?,
                        target_identity,
                    },
                })
            }
            3 => {
                let request_id =
                    PatchbayInteractionRequestId::new(read_field(encoded, &mut cursor)?)?;
                let edit = decode_edit(encoded, &mut cursor)?;
                require_end(encoded, cursor)?;
                Self::edit(request_id, edit)
            }
            _ => Err(InteractionError::MalformedValue),
        }
    }
}

fn action_from_intent(intent: &str) -> Option<PatchbayAction> {
    Some(match intent {
        "conduit.intent/open@1" => PatchbayAction::OpenBack,
        "conduit.intent/save@1" => PatchbayAction::Save,
        "conduit.intent/toggle-linear-view@1" => PatchbayAction::ToggleLinearView,
        "conduit.intent/birth@1" => PatchbayAction::Birth,
        "conduit.intent/wake@1" => PatchbayAction::Wake,
        "conduit.intent/lull@1" => PatchbayAction::Lull,
        "conduit.intent/plan@1" => PatchbayAction::Plan,
        "conduit.intent/play@1" => PatchbayAction::Play,
        "conduit.intent/stop@1" => PatchbayAction::Stop,
        "conduit.intent/hold@1" => PatchbayAction::Hold,
        _ => return None,
    })
}

fn read_u64(input: &[u8], cursor: &mut usize) -> Result<u64, InteractionError> {
    let end = cursor
        .checked_add(8)
        .ok_or(InteractionError::MalformedValue)?;
    let bytes = input
        .get(*cursor..end)
        .and_then(|bytes| <[u8; 8]>::try_from(bytes).ok())
        .ok_or(InteractionError::MalformedValue)?;
    *cursor = end;
    Ok(u64::from_le_bytes(bytes))
}

fn read_i64(input: &[u8], cursor: &mut usize) -> Result<i64, InteractionError> {
    let end = cursor
        .checked_add(8)
        .ok_or(InteractionError::MalformedValue)?;
    let bytes = input
        .get(*cursor..end)
        .and_then(|bytes| <[u8; 8]>::try_from(bytes).ok())
        .ok_or(InteractionError::MalformedValue)?;
    *cursor = end;
    Ok(i64::from_le_bytes(bytes))
}

fn push_blob(output: &mut Vec<u8>, value: &[u8]) -> Result<(), InteractionError> {
    let length = u32::try_from(value.len()).map_err(|_| InteractionError::ValueTooLarge)?;
    output.extend_from_slice(&length.to_le_bytes());
    output.extend_from_slice(value);
    Ok(())
}

fn read_blob(input: &[u8], cursor: &mut usize) -> Result<Vec<u8>, InteractionError> {
    let length_end = cursor
        .checked_add(4)
        .ok_or(InteractionError::MalformedValue)?;
    let length = input
        .get(*cursor..length_end)
        .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
        .map(u32::from_le_bytes)
        .ok_or(InteractionError::MalformedValue)? as usize;
    *cursor = length_end;
    let end = cursor
        .checked_add(length)
        .ok_or(InteractionError::MalformedValue)?;
    let value = input
        .get(*cursor..end)
        .ok_or(InteractionError::MalformedValue)?
        .to_vec();
    *cursor = end;
    Ok(value)
}

fn require_end(input: &[u8], cursor: usize) -> Result<(), InteractionError> {
    (cursor == input.len())
        .then_some(())
        .ok_or(InteractionError::MalformedValue)
}

pub(super) fn validate_field(value: &str) -> Result<(), InteractionError> {
    if value.is_empty() || value.len() > MAX_INTERACTION_ID_BYTES {
        Err(InteractionError::InvalidIdentity)
    } else {
        Ok(())
    }
}

fn push_field(output: &mut Vec<u8>, value: &str) -> Result<(), InteractionError> {
    validate_field(value)?;
    let length = u16::try_from(value.len()).map_err(|_| InteractionError::ValueTooLarge)?;
    output.extend_from_slice(&length.to_le_bytes());
    output.extend_from_slice(value.as_bytes());
    Ok(())
}

fn read_field(input: &[u8], cursor: &mut usize) -> Result<String, InteractionError> {
    let end = cursor
        .checked_add(2)
        .ok_or(InteractionError::MalformedValue)?;
    let length = input
        .get(*cursor..end)
        .and_then(|bytes| <[u8; 2]>::try_from(bytes).ok())
        .map(u16::from_le_bytes)
        .ok_or(InteractionError::MalformedValue)? as usize;
    *cursor = end;
    let end = cursor
        .checked_add(length)
        .ok_or(InteractionError::MalformedValue)?;
    let value = std::str::from_utf8(
        input
            .get(*cursor..end)
            .ok_or(InteractionError::MalformedValue)?,
    )
    .map_err(|_| InteractionError::MalformedValue)?;
    *cursor = end;
    validate_field(value)?;
    Ok(value.into())
}
