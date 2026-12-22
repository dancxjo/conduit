//! Unscripted room progression. The spoken encounter owns routing. The
//! observer only learns when to listen and which committed text to render.
use super::{host, reply, room, Instant, Owner, Questions, Viewer};
use host::body_execution::{
    spoken_encounter::{OwnerEncounter, OwnerSpokenRoute, SpokenObservation},
    spoken_follow_up::ActiveSpokenFollowUp,
};
use host::spoken_face_mask::SpokenFaceSession;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Reading,
    Chat,
}

#[derive(Default)]
pub(super) struct Dialogue {
    observation: u64,
    previous_admission: Option<Instant>,
    routes: [Option<Route>; 6],
    audit_file: Option<std::fs::File>,
    reply: Option<reply::Readout>,
    draining: bool,
}

impl Dialogue {
    pub(super) fn finish_deadline(&self, lab: &room::Output) {
        assert!(
            !self.draining && self.reply.is_none(),
            "deadline interrupted a reply"
        );
        eprintln!(
            "Resident service deadline after {} drained replies",
            lab.turn - 1
        );
        if std::env::var_os("CONDUIT_PROOF_ROOM_AUDIT").is_some() {
            assert_eq!(lab.turn, 7, "expected six drains and another listen");
            self.audit(true);
        }
    }

    fn audit(&self, renewal: bool) {
        // The independent stimulus audit is retrospective. No cue
        // or expected route participates in dispatch or playback.
        if self.audit_file.is_some() {
            use Route::{Chat, Reading};

            let count = usize::try_from(self.observation).unwrap();
            let scheduled = if renewal { 9 } else { 6 };
            assert!((scheduled..=scheduled + 8).contains(&count));
            assert_eq!(self.routes[..4], [Reading, Chat, Reading, Chat].map(Some));
            if renewal {
                assert_eq!(self.routes[4..], [Reading, Reading].map(Some));
            }
        }
    }

    fn record_route(&mut self, turn: u64, route: Route, observed: Instant) {
        if let Some(previous) = self.previous_admission.replace(observed) {
            eprintln!(
                "Elapsed between admitted observations {turn}: {:?}",
                observed.duration_since(previous)
            );
        }
        if let Some(slot) = self.routes.get_mut(turn as usize - 1) {
            *slot = Some(route);
        }
    }

    pub(super) fn progress(
        &mut self,
        owner: &mut Owner,
        encounter: &mut OwnerEncounter<ActiveSpokenFollowUp>,
        questions: &mut Questions,
        lab: &mut room::Output,
        viewer: &mut Viewer,
    ) -> bool {
        if self.draining {
            if !lab.drained() {
                return false;
            }
            let resumed = Instant::now();
            if self.audit_file.is_some() {
                // A late completion cannot release the current reply.
                assert_eq!(
                    encounter.resume_listening(&owner.session, self.observation - 1, resumed),
                    Err(host::body_execution::spoken_encounter::EncounterRefusal::StaleObservation)
                );
            }
            encounter
                .resume_listening(&owner.session, self.observation, resumed)
                .unwrap();
            self.draining = false;
            if lab.final_reply() {
                self.audit(false);
                return true;
            }
            lab.turn += 1;
        }
        if let Some(reply) = &mut self.reply {
            if let Some(text) = reply.progress(owner, Some(lab), viewer) {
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
        let received = Instant::now();
        self.observation += 1;
        let face = owner.local_face_snapshot().unwrap();
        let mask = viewer.present(&face);
        let show = mask.show().unwrap();
        let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
        let turn = input.qualified_turn();
        let observed = Instant::now();
        let route = encounter
            .route(
                &owner.session,
                &mut reader,
                SpokenObservation {
                    face: &face,
                    show,
                    turn: &turn,
                    sequence: self.observation,
                    now: observed,
                },
            )
            .unwrap();
        if let Some(path) = std::env::var_os("CONDUIT_PROOF_ROOM_AUDIT") {
            use std::io::Write;

            // Keep a bounded prefix even when the observer stops at a refusal.
            // No expected text or cue positions enter the owner.
            assert!(self.observation <= 17);
            let mut digest = [0; 32];
            if let Some(bytes) = turn.user_event() {
                let event = conduit_tongues::decode_recognition_event(bytes).unwrap();
                if let Some(message) = conduit_tongues::committed_user_message(&event).unwrap() {
                    digest = phrase_digest(&message.text);
                }
            }
            self.audit_file
                .get_or_insert_with(|| std::fs::File::create_new(path).unwrap())
                .write_all(&digest)
                .unwrap();
        }
        match route {
            OwnerSpokenRoute::PerceptionOnly => {
                assert!(reader.take_text_readout().unwrap().is_none());
                lab.opening_result(false);
                eprintln!("Observation {} remained perception only", self.observation);
            }
            OwnerSpokenRoute::Reading(_) => {
                self.record_route(lab.turn, Route::Reading, observed);
                let reading = reader.take_text_readout().unwrap().unwrap();
                assert_eq!(reading.show_id, show.show_id.as_str());
                assert_eq!(reading.face_revision, face.revision);
                assert!(!reading.clauses.is_empty());
                assert!(reading.clauses.len() <= conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS);
                encounter
                    .wait_for_reply(&owner.session, self.observation)
                    .unwrap();
                lab.opening_result(true);
                for (index, clause) in reading.clauses.iter().enumerate() {
                    lab.send(lab.turn, index.try_into().unwrap(), clause);
                }
                lab.finish();
                self.draining = true;
                eprintln!("Resident reading {}", lab.turn);
            }
            OwnerSpokenRoute::Chat(pending) => {
                self.record_route(lab.turn, Route::Chat, observed);
                let identity = pending.action().message().turn_identity.clone();
                let receipt = owner.apply_runtime_chat_action(show, pending).unwrap();
                assert_eq!(receipt["turn_identity"], identity);
                encounter
                    .wait_for_reply(&owner.session, self.observation)
                    .unwrap();
                lab.opening_result(true);
                self.reply = Some(reply::Readout::new(identity));
                eprintln!("Resident Chat {}", lab.turn);
            }
        }
        eprintln!(
            "Recognized input to owner decision {:?}",
            received.elapsed()
        );
        false
    }
}

// Only synthetic English cues are compared. Preserve token boundaries so
// "makes snow" cannot match "makes no" after punctuation is discarded.
fn phrase_digest(text: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    for word in text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        digest.update(word.to_ascii_lowercase());
        digest.update([0]);
    }
    digest.finalize().into()
}

#[test]
fn cue_comparison_ignores_case_and_punctuation_but_preserves_words() {
    assert_eq!(phrase_digest("Hey, Pete!"), phrase_digest(" hey PETE "));
    assert_ne!(phrase_digest("makes snow"), phrase_digest("makes no"));
    assert_ne!(phrase_digest("a part"), phrase_digest("apart"));
    assert_ne!(phrase_digest("why ice"), phrase_digest("ice"));
}
