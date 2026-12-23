//! Follow-up belongs to the current owner. Routing a Chat request is
//! provisional until the current Face and finite input queue accept it.
use super::{
    ActiveSpokenFollowUp, BodyLifecycleSession, EncounterRefusal, Instant, OwnerEncounter,
};
use crate::body_execution::CommittedFaceContribution;
use crate::hosted_microphone::PlaybackEchoTurn;
use crate::spoken_face_mask::{
    ReaderResult, SpokenChatAction, SpokenFaceSession, SpokenRecognitionInteraction,
};
use crate::{BodyLiveForeAdmission, BodyLiveForeQueue};
use conduit_face::{Face, MaskShow};

pub struct SpokenObservation<'a> {
    pub face: &'a Face,
    pub show: &'a MaskShow,
    pub turn: &'a PlaybackEchoTurn<'a>,
    /// Monotonic within this owner encounter across Mask refreshes.
    /// Retries keep their original sequence until admission.
    pub sequence: u64,
    pub now: Instant,
}

pub enum OwnerSpokenRoute<'a> {
    PerceptionOnly,
    Reading(ReaderResult),
    Chat(PendingSpokenChat<'a>),
}

/// Exclusive access preserves the exact observation time through admission.
/// Dropping this value leaves the previous follow-up deadline unchanged.
pub struct PendingSpokenChat<'a> {
    owner: &'a mut OwnerEncounter<ActiveSpokenFollowUp>,
    action: SpokenChatAction,
    sequence: u64,
}

impl OwnerEncounter<ActiveSpokenFollowUp> {
    fn accept(&mut self, sequence: u64) {
        self.last_admitted = Some(sequence);
        self.follow.accept_observed();
    }

    fn check_face(
        &self,
        session: &BodyLifecycleSession,
        face: &Face,
    ) -> Result<(), EncounterRefusal> {
        let active = self.binding.current(session)?;
        let play = session
            .realization()
            .and_then(|r| r.play.as_ref())
            .ok_or(EncounterRefusal::NoPlay)?;
        // A composite Body Face names the Body and Wake. Individual
        // contributions can additionally name an exact producing Plan and Play.
        let basis = &face.basis;
        if active != self.follow.play()
            || basis.body_id.as_ref() != Some(&play.body_id)
            || basis.wake_id.as_ref() != Some(&play.wake_id)
            || basis.active_play_id.as_ref().is_some_and(|id| id != active)
            || basis.plan_id.as_ref().is_some_and(|id| id != &play.plan_id)
        {
            return Err(EncounterRefusal::WrongFace);
        }
        Ok(())
    }

    pub fn route(
        &mut self,
        session: &BodyLifecycleSession,
        mask: &mut SpokenFaceSession,
        input: SpokenObservation<'_>,
    ) -> Result<OwnerSpokenRoute<'_>, EncounterRefusal> {
        self.check_face(session, input.face)?;
        // Reject replay before observing its clock or mutating the reader.
        // Perception alone and unsuccessful submissions consume no admission.
        if self
            .last_admitted
            .is_some_and(|last| input.sequence <= last)
        {
            return Err(EncounterRefusal::StaleObservation);
        }
        let encounter = self.turn(session, input.now)?;
        let routed = mask
            .route_encounter(
                input.face,
                input.show,
                input.turn,
                encounter,
                input.sequence,
            )
            .map_err(EncounterRefusal::Mask)?;
        Ok(match routed {
            SpokenRecognitionInteraction::PerceptionOnly => OwnerSpokenRoute::PerceptionOnly,
            SpokenRecognitionInteraction::Reading(result) => {
                if result.reading {
                    self.accept(input.sequence);
                }
                OwnerSpokenRoute::Reading(result)
            }
            SpokenRecognitionInteraction::Chat(action) => {
                OwnerSpokenRoute::Chat(PendingSpokenChat {
                    owner: self,
                    sequence: input.sequence,
                    action,
                })
            }
        })
    }
}

impl PendingSpokenChat<'_> {
    pub fn action(&self) -> &SpokenChatAction {
        &self.action
    }

    pub fn submit(
        self,
        session: &BodyLifecycleSession,
        committed: &CommittedFaceContribution,
        face: &Face,
        show: &MaskShow,
        queue: &BodyLiveForeQueue,
    ) -> Result<(SpokenChatAction, BodyLiveForeAdmission), String> {
        self.owner
            .check_face(session, face)
            .map_err(|error| format!("spoken encounter refused: {error:?}"))?;
        let admission = self
            .action
            .submit_to_resident_chat(committed, face, show, queue)?;
        if matches!(admission, BodyLiveForeAdmission::Accepted { .. }) {
            self.owner.accept(self.sequence);
        }
        Ok((self.action, admission))
    }
}
