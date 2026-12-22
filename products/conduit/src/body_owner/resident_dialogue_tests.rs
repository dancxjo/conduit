//! Unscripted room progression. The spoken encounter owns routing. The
//! observer only learns when to listen and which committed text to render.
use super::{host, present, reply, room, Instant, Owner, Questions};
use host::body_execution::{
    spoken_encounter::{OwnerEncounter, OwnerSpokenRoute, SpokenObservation},
    spoken_follow_up::ActiveSpokenFollowUp,
};
use host::spoken_face_mask::SpokenFaceSession;

#[derive(Default)]
pub(super) struct Dialogue {
    observation: u64,
    reply: Option<reply::Readout>,
    draining: bool,
}

impl Dialogue {
    pub(super) fn progress(
        &mut self,
        owner: &mut Owner,
        encounter: &mut OwnerEncounter<ActiveSpokenFollowUp>,
        questions: &mut Questions,
        lab: &mut room::Output,
    ) -> bool {
        if self.draining {
            if !lab.drained() {
                return false;
            }
            self.draining = false;
            if lab.turn == lab.last {
                return true;
            }
            lab.turn += 1;
        }
        if let Some(reply) = &mut self.reply {
            if let Some(text) = reply.progress(owner, Some(lab)) {
                assert!(!text.trim().is_empty());
                self.reply = None;
                lab.finish();
                self.draining = true;
            }
            return false;
        }
        let Some(input) = questions.poll_recorded(lab.turn) else {
            return false;
        };
        self.observation += 1;
        let face = owner.local_face_snapshot().unwrap();
        let (mask, _execution) = present(&face);
        let show = mask.show().unwrap();
        let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
        let turn = input.qualified_turn();
        let route = encounter
            .route(
                &owner.session,
                &mut reader,
                SpokenObservation {
                    face: &face,
                    show,
                    turn: &turn,
                    sequence: self.observation,
                    now: Instant::now(),
                },
            )
            .unwrap();
        match route {
            OwnerSpokenRoute::PerceptionOnly => {
                assert!(reader.take_text_readout().unwrap().is_none());
                lab.opening_result(false);
                eprintln!("Observation {} remained perception only", self.observation);
            }
            OwnerSpokenRoute::Reading(_) => {
                let reading = reader.take_text_readout().unwrap().unwrap();
                assert_eq!(reading.show_id, show.show_id.as_str());
                assert_eq!(reading.face_revision, face.revision);
                assert!(!reading.clauses.is_empty());
                assert!(reading.clauses.len() <= conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS);
                lab.opening_result(true);
                for (index, clause) in reading.clauses.iter().enumerate() {
                    lab.send(lab.turn, index.try_into().unwrap(), clause);
                }
                lab.finish();
                self.draining = true;
                eprintln!("Resident reading {}", lab.turn);
            }
            OwnerSpokenRoute::Chat(pending) => {
                let identity = pending.action().message().turn_identity.clone();
                let receipt = owner.apply_runtime_chat_action(show, pending).unwrap();
                assert_eq!(receipt["turn_identity"], identity);
                lab.opening_result(true);
                self.reply = Some(reply::Readout::new(identity));
                eprintln!("Resident Chat {}", lab.turn);
            }
        }
        false
    }
}
