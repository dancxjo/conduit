//! Chat contributions leave canonical Body presentation to the current owner.
use alloc::format;
use conduit_body::BodyPlayIdentity;
use conduit_core::CheckedPlotId;
use conduit_face::{
    json_model_preflight::{face_model_preparation_bytes, native_face_json_shape},
    Face, FaceContributionBasis, FaceFragment, FaceRole,
};

use crate::{ChatFaceState, ChatStateRefusal, CHAT_MESSAGE_TARGET, CHAT_SEND_ACTION};

impl ChatFaceState {
    /// The admitting owner supplies the route basis and projects the Body subject.
    pub fn face_fragment(
        &self,
        basis: FaceContributionBasis,
    ) -> Result<FaceFragment, ChatStateRefusal> {
        fragment(self.face()?, basis)
    }
}

/// Decode one bounded Chat Fore after the caller authenticates the commit and
/// admits its resident route. The selected workspace must already be funded.
pub fn decode_resident_chat_fragment(
    bytes: &[u8],
    play: &BodyPlayIdentity,
    plot: CheckedPlotId,
    workspace_bytes: usize,
) -> Result<FaceFragment, ChatStateRefusal> {
    let invalid = ChatStateRefusal::InvalidFace;
    if bytes.len() > crate::MAXIMUM_COMMITTED_CHAT_FACE_BYTES as usize {
        return Err(invalid);
    }
    let shape = native_face_json_shape(bytes).map_err(|_| invalid)?;
    let preparation_bytes = face_model_preparation_bytes(shape).ok_or(invalid)?;
    if preparation_bytes > workspace_bytes {
        return Err(invalid);
    }
    let face = serde_json::from_slice(bytes).map_err(|_| invalid)?;
    resident_chat_fragment(face, play, plot)
}

fn resident_chat_fragment(
    mut face: Face,
    play: &BodyPlayIdentity,
    plot: CheckedPlotId,
) -> Result<FaceFragment, ChatStateRefusal> {
    let invalid = ChatStateRefusal::InvalidFace;
    face.validate().map_err(|_| invalid)?;
    if face.basis.body_id.as_ref() != Some(&play.body_id)
        || face.basis.wake_id.as_ref() != Some(&play.wake_id)
        || face
            .basis
            .checked_plot_id
            .as_ref()
            .is_some_and(|source| source != &plot)
        || face
            .basis
            .plan_id
            .as_ref()
            .is_some_and(|plan| plan != &play.plan_id)
        || face
            .basis
            .active_play_id
            .as_ref()
            .is_some_and(|active| active != &play.active_play_id)
        || !face.actions.iter().any(|action| {
            action.identity == CHAT_SEND_ACTION
                && action.intent == CHAT_SEND_ACTION
                && action.target == CHAT_MESSAGE_TARGET
        })
    {
        return Err(invalid);
    }

    let body = format!("body/{}", play.body_id.as_str());
    let mut body_subjects = face
        .subjects
        .iter()
        .filter(|subject| subject.role == FaceRole::Body);
    if !matches!(body_subjects.next(), Some(subject) if subject.identity == body)
        || body_subjects.next().is_some()
    {
        return Err(invalid);
    }
    face.subjects.retain(|subject| subject.identity != body);
    face.relationships
        .retain(|relation| relation.source != body && relation.target != body);
    face.properties.retain(|property| property.subject != body);
    face.disclosures
        .retain(|disclosure| disclosure.subject != body);
    fragment(
        face,
        FaceContributionBasis {
            checked_plot_id: plot,
            plan_id: play.plan_id.clone(),
            active_play_id: play.active_play_id.clone(),
            required_interaction_context: None,
        },
    )
}

fn fragment(face: Face, basis: FaceContributionBasis) -> Result<FaceFragment, ChatStateRefusal> {
    let fragment = FaceFragment {
        basis,
        subjects: face.subjects,
        relationships: face.relationships,
        composition: face.composition,
        properties: face.properties,
        text: face.text,
        actions: face.actions,
        disclosures: face.disclosures,
        temporal_references: face.temporal_references,
        temporal_facts: face.temporal_facts,
    };
    fragment
        .validate_bounds()
        .map(|()| fragment)
        .map_err(|_| ChatStateRefusal::InvalidFace)
}
