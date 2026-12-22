//! Prepare explicit forms of address against the retained Body name. A Mask
//! may refresh during the encounter, but cannot carry it to a different Play.
use super::spoken_follow_up::{ActiveSpokenFollowUp, FollowUpRefusal, PreparedSpokenFollowUp};
use crate::spoken_face_mask::{PreparedSpokenEncounter, SpokenEncounterTurn};
use conduit_body::{BodyId, BodyLifecycleSession};
use conduit_core::ActivePlayId;
use conduit_plot::PortableExpressionProgram;
use conduit_text::{AddressConfigurationError, AddressSet};
use std::time::Instant;

#[derive(Debug, PartialEq, Eq)]
pub enum EncounterRefusal {
    Names(AddressConfigurationError),
    Policy,
    FollowUp(FollowUpRefusal),
    WrongBody,
    NameChanged,
    NoPlay,
    WrongFace,
    StaleObservation,
    Mask(crate::spoken_face_mask::SpokenFaceRefusal),
}

struct AddressBinding {
    body: BodyId,
    full: String,
    names: AddressSet,
    policy: PreparedSpokenEncounter,
}

impl AddressBinding {
    fn current<'a>(
        &self,
        session: &'a BodyLifecycleSession,
    ) -> Result<&'a ActivePlayId, EncounterRefusal> {
        let evidence = session.evidence();
        if self.body != evidence.body_id {
            return Err(EncounterRefusal::WrongBody);
        }
        if self.full != evidence.friendly_name {
            return Err(EncounterRefusal::NameChanged);
        }
        session
            .realization()
            .and_then(|r| r.play.as_ref())
            .map(|p| &p.active_play_id)
            .ok_or(EncounterRefusal::NoPlay)
    }
}

pub struct OwnerEncounter<F> {
    binding: AddressBinding,
    follow: F,
    last_admitted: Option<u64>,
}

impl OwnerEncounter<PreparedSpokenFollowUp> {
    /// The caller supplies a given name explicitly. Display order carries no
    /// naming semantics. Aliases affect address matching only.
    pub fn prepare(
        session: &BodyLifecycleSession,
        given: &str,
        aliases: &[&str],
        encounter: &PortableExpressionProgram,
        follow: &PortableExpressionProgram,
    ) -> Result<Self, EncounterRefusal> {
        let evidence = session.evidence();
        let names = AddressSet::for_person(given, &evidence.friendly_name, aliases)
            .map_err(EncounterRefusal::Names)?;
        Ok(Self {
            last_admitted: None,
            binding: AddressBinding {
                body: evidence.body_id.clone(),
                full: evidence.friendly_name.clone(),
                names,
                policy: PreparedSpokenEncounter::prepare(encounter)
                    .map_err(|_| EncounterRefusal::Policy)?,
            },
            follow: PreparedSpokenFollowUp::prepare(follow).map_err(EncounterRefusal::FollowUp)?,
        })
    }

    pub fn bind(
        self,
        session: &BodyLifecycleSession,
    ) -> Result<OwnerEncounter<ActiveSpokenFollowUp>, EncounterRefusal> {
        let play = self.binding.current(session)?;
        Ok(OwnerEncounter {
            last_admitted: None,
            binding: self.binding,
            follow: self.follow.bind(play.clone()),
        })
    }
}

impl OwnerEncounter<ActiveSpokenFollowUp> {
    /// Reserve the listening interval for the reply to this exact admission.
    pub fn wait_for_reply(
        &mut self,
        session: &BodyLifecycleSession,
        sequence: u64,
    ) -> Result<(), EncounterRefusal> {
        let play = self.binding.current(session)?;
        if self.last_admitted != Some(sequence) {
            return Err(EncounterRefusal::StaleObservation);
        }
        self.follow
            .wait_for_reply(play)
            .map_err(EncounterRefusal::FollowUp)
    }

    pub fn resume_listening(
        &mut self,
        session: &BodyLifecycleSession,
        sequence: u64,
        now: Instant,
    ) -> Result<(), EncounterRefusal> {
        let play = self.binding.current(session)?;
        if self.last_admitted != Some(sequence) {
            return Err(EncounterRefusal::StaleObservation);
        }
        self.follow
            .resume_listening(play, now)
            .map_err(EncounterRefusal::FollowUp)
    }

    pub fn turn(
        &mut self,
        session: &BodyLifecycleSession,
        now: Instant,
    ) -> Result<SpokenEncounterTurn<'_>, EncounterRefusal> {
        let play = self.binding.current(session)?;
        if play != self.follow.play() {
            return Err(EncounterRefusal::FollowUp(FollowUpRefusal::WrongPlay));
        }
        Ok(SpokenEncounterTurn {
            policy: &self.binding.policy,
            addresses: &self.binding.names,
            current_follow_up: self
                .follow
                .current(play, now)
                .map_err(EncounterRefusal::FollowUp)?,
        })
    }
}

mod dispatch;
pub use dispatch::{OwnerSpokenRoute, PendingSpokenChat, SpokenObservation};
