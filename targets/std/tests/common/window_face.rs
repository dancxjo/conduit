//! Synthetic correlation across capture sessions. This is a deterministic
//! repeat-input check, not a speaker threshold or evidence of identification.
use super::{ExactVectorManifest, VectorSearchValue};
use conduit_chat::{prepare_private_human_turns, ChatFaceConfiguration, ChatFaceState};
use conduit_std_host::hosted_microphone::{
    FiniteCaptureSource, PlaybackEchoTurn, QualifiedRecognitionInterval,
};
#[path = "gallery_expression.rs"]
mod checked;
#[path = "gallery_graphics.rs"]
mod graphics;
#[path = "../../../../plots/live-conversation/proof/familiarity.rs"]
mod proof;
use crate::{face_fixture, scanout};
use conduit_std_host::spoken_face_mask::{
    CapturedChatTurn, SpokenFaceSession, SpokenRecognitionInteraction,
};

pub(super) struct Projection<'a> {
    owner: &'a super::Current,
    shared: conduit_face::Face,
    capture: CapturedChatTurn,
    text: String,
    index: usize,
    required_support: u64,
    minimum_score: u64,
}

impl<'a> Projection<'a> {
    pub(super) fn turns(
        turns: [&PlaybackEchoTurn<'_>; 3],
        active: FiniteCaptureSource,
        owner: &'a super::Current,
    ) -> [Self; 3] {
        let mut chat = ChatFaceState::new(ChatFaceConfiguration {
            title: "Chat".into(),
            history_label: "History".into(),
            input_label: "Message".into(),
            submit_label: "Send".into(),
            status_label: "Status".into(),
            maximum_message_bytes: 256,
            maximum_history_items: 4,
        })
        .unwrap();
        chat.set_connection(conduit_chat::ChatConnectionState::Connected)
            .unwrap();
        let mut sequence = 0;
        let captures = turns.map(|turn| {
            if chat.body_reply_pending() {
                chat.finish_body_reply_stream().unwrap();
            }
            let face = chat.face().unwrap();
            let show = face_fixture::available_mask_show(&face);
            let mut mask = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
            sequence += 1;
            let SpokenRecognitionInteraction::Chat(action) = mask
                .route_recognized_interaction(&face, &show, turn, None, sequence)
                .unwrap()
            else {
                panic!("expected a Chat action")
            };
            let message = action.message();
            chat.receive_committed_human(&message.turn_identity, message.text.as_bytes())
                .unwrap();
            let text = message.text.clone();
            let capture = action.into_captured_turn(active).unwrap();
            (capture, text)
        });
        for (index, (capture, text)) in captures.iter().enumerate() {
            assert_eq!(text, &captures[0].1);
            for (other, turn) in turns.iter().enumerate() {
                let key = active.qualify(turn.interval()).unwrap();
                assert_eq!(capture.turn_for(key).is_some(), index == other);
            }
        }
        let context = scanout::context();
        let face = chat.face_for_body(&context).unwrap();
        let basis = conduit_face::FaceBasis {
            body_id: Some(context.body_id),
            wake_id: Some(context.wake_id),
            ..face.basis.clone()
        };
        let shared = face.with_basis(basis).unwrap();
        for ((capture, _), input) in captures.iter().zip(turns) {
            let key = active.qualify(input.interval()).unwrap();
            let id = capture.turn_for(key).unwrap();
            assert!(conduit_chat::committed_human_subject(&shared, id)
                .unwrap()
                .is_some());
        }
        let mut rows = captures.into_iter().enumerate();
        std::array::from_fn(|_| {
            let (index, (capture, text)) = rows.next().unwrap();
            Self {
                owner,
                shared: shared.clone(),
                index,
                required_support: 1,
                minimum_score: 2_000_000,
                capture,
                text,
            }
        })
    }

    // Numerical controls for this pinned tone fixture only.
    pub(super) fn require_pair(mut self) -> Self {
        self.required_support = 2;
        self.minimum_score = 1_990_000;
        self
    }

    pub(super) fn check(
        &self,
        result: &VectorSearchValue<String>,
        manifest: &ExactVectorManifest,
        current: u64,
        latest: &super::Current,
        window: QualifiedRecognitionInterval,
        expected: bool,
    ) -> Option<(&str, &str)> {
        use proof::read;
        let mut rank = proof::ranker(
            checked::expression(
                include_str!("../../../../plots/live-conversation/familiarity-ranking.conduit"),
                "familiarity-ranking",
            ),
            result.index_generation,
            self.required_support,
        );
        let mut display = proof::display(checked::expression(
            include_str!("../../../../plots/live-conversation/familiarity-display.conduit"),
            "familiarity-display",
        ));
        let samples: Vec<_> = result
            .hits
            .iter()
            .map(|hit| {
                let slot = hit.value.strip_prefix("slot/").unwrap().parse().unwrap();
                // Map the cosine grid [-1,1] to unsigned millionths. Only a
                // near-exact repeated tone is expected to reach the top bin.
                let cosine = f64::from(hit.score.value());
                assert!((-1.0..=1.0).contains(&cosine));
                (
                    u64::from(hit.rank),
                    hit.index_generation,
                    slot,
                    ((cosine + 1.0) * 1_000_000.0).round() as u64,
                )
            })
            .collect();
        let state = rank(manifest.pages().len() as u64, &samples);
        if let [winner, runner_up, third] = samples.as_slice() {
            if winner.2 == runner_up.2 && third.2 != winner.2 {
                let weakest = if self.required_support == 2 {
                    runner_up
                } else {
                    winner
                };
                assert_eq!(read(&state, "score"), weakest.3);
                assert_eq!(read(&state, "separation"), weakest.3 - third.3);
            }
        }
        if samples.len() < manifest.pages().len() || samples.iter().all(|hit| hit.2 == samples[0].2)
        {
            assert_eq!(read(&state, "comparison_complete"), 0);
        }
        let slot = usize::try_from(read(&state, "winner")).unwrap();
        let selected = manifest.root().reference().encode().unwrap();
        let evidence = [
            (
                "current_manifest",
                u64::from(self.owner.manifest == selected && latest.manifest == selected),
            ),
            (
                "same_utterance",
                u64::from(self.capture.turn_for(window).is_some()),
            ),
            ("gallery_generation", current),
            ("result_generation", read(&state, "generation")),
            ("winner_slot", read(&state, "winner")),
            ("binding_slot", slot as u64),
            ("result_consent_revision", self.owner.consent_revision),
            ("binding_revision", self.owner.binding_revision),
            ("score", read(&state, "score")),
            ("minimum_score", self.minimum_score),
            ("separation", read(&state, "separation")),
            ("minimum_separation", 1),
            ("comparison_complete", read(&state, "comparison_complete")),
        ];
        let mut project = |changes: &[(&str, u64)], named: bool| {
            let mut current = evidence.to_vec();
            for pair in [
                ("current_consent_revision", latest.consent_revision),
                ("consent_current", u64::from(latest.consent_current[slot])),
                (
                    "confirmed_binding",
                    u64::from(latest.bindings[slot].is_some()),
                ),
                ("current_binding_revision", latest.binding_revision),
            ] {
                if !changes.iter().any(|(key, _)| *key == pair.0) {
                    current.push(pair);
                }
            }
            current.extend_from_slice(changes);
            let eligible = display(&current);
            assert_eq!(
                eligible, named,
                "changed evidence: {changes:?}, tone ranks: {samples:?}"
            );
            let approval = eligible.then(|| {
                (
                    self.capture.turn_for(window).unwrap(),
                    self.owner.bindings[slot].as_deref().unwrap(),
                )
            });
            let mut labels = ["Human"; 3];
            if named {
                labels[self.index] = latest.bindings[self.index].as_deref().unwrap();
            }
            self.check_view(approval.as_slice(), labels);
            approval
        };
        let approval = project(&[], expected);
        if expected {
            // Hold the search result, gallery generation and Chat row fixed.
            // Withdrawal takes effect even before a replacement index exists.
            project(&[("private_view", 0)], false);
            project(&[("consent_current", 0)], false);
            // Re-granting consent must not revive this same cached result.
            project(
                &[("current_consent_revision", latest.consent_revision + 2)],
                false,
            );
            // Independently, a correction invalidates the old chosen name.
            project(
                &[("current_binding_revision", latest.binding_revision + 1)],
                false,
            );
        }
        approval
    }

    pub(super) fn check_pair(&self, approvals: [(&str, &str); 2]) {
        self.check_view(&approvals, ["Alex", "Sam", "Human"]);
    }

    fn check_view(&self, approvals: &[(&str, &str)], expected: [&str; 3]) {
        let view = prepare_private_human_turns(
            &self.shared,
            &self.shared.identity,
            approvals,
            self.shared.revision + 1,
        )
        .unwrap()
        .unwrap_or_else(|| self.shared.clone());
        assert_eq!(view.text, self.shared.text);
        if approvals.is_empty() {
            assert_eq!(view, self.shared);
        } else {
            assert_ne!(view.identity, self.shared.identity);
        }
        if approvals.len() == 2 {
            scanout::replace(&self.shared, &view, approvals);
        }
        let rows = graphics::headings(view);
        let labels: Vec<_> = rows
            .windows(2)
            .filter(|w| w[1] == self.text)
            .map(|w| w[0].as_str())
            .collect();
        assert_eq!(labels, expected);
    }
}
