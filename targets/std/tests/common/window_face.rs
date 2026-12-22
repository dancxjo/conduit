//! Synthetic correlation across capture sessions. This is a deterministic
//! repeat-input check, not a speaker threshold or evidence of identification.
use super::{ExactVectorManifest, VectorSearchValue};
use conduit_chat::{prepare_private_human_face, ChatFaceConfiguration, ChatFaceState};
use conduit_std_host::hosted_microphone::{
    FiniteCaptureSource, PlaybackEchoTurn, QualifiedRecognitionInterval,
};
#[path = "gallery_expression.rs"]
mod checked;
#[path = "gallery_graphics.rs"]
mod graphics;
#[path = "../../../../plots/live-conversation/proof/familiarity.rs"]
mod proof;
#[path = "window_scanout.rs"]
mod scanout;

pub(super) struct Projection<'a> {
    owner: &'a super::Current,
    shared: conduit_face::Face,
    interval: QualifiedRecognitionInterval,
    turn: String,
    text: String,
}

impl<'a> Projection<'a> {
    pub(super) fn new(
        turn: &PlaybackEchoTurn<'_>,
        active: FiniteCaptureSource,
        owner: &'a super::Current,
    ) -> Self {
        let event = conduit_tongues::decode_recognition_event(turn.user_event().unwrap()).unwrap();
        let message = conduit_tongues::committed_user_message(&event)
            .unwrap()
            .unwrap();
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
        chat.receive_committed_human(&message.turn_identity, message.text.as_bytes())
            .unwrap();
        let context = scanout::context();
        let face = chat.face_for_body(&context).unwrap();
        let basis = conduit_face::FaceBasis {
            body_id: Some(context.body_id),
            wake_id: Some(context.wake_id),
            ..face.basis.clone()
        };
        Self {
            owner,
            shared: face.with_basis(basis).unwrap(),
            interval: active.qualify(turn.interval()).unwrap(),
            turn: message.turn_identity,
            text: message.text,
        }
    }

    pub(super) fn check(
        &self,
        result: &VectorSearchValue<String>,
        manifest: &ExactVectorManifest,
        current: u64,
        latest: &super::Current,
        window: QualifiedRecognitionInterval,
        expected: bool,
    ) {
        use proof::read;
        let mut rank = proof::ranker(
            checked::expression(
                include_str!("../../../../plots/live-conversation/familiarity-ranking.conduit"),
                "familiarity-ranking",
            ),
            result.index_generation,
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
        let evidence = [
            ("same_utterance", u64::from(window == self.interval)),
            ("gallery_generation", current),
            ("result_generation", read(&state, "generation")),
            ("winner_slot", read(&state, "winner")),
            ("binding_slot", self.owner.binding.as_ref().unwrap().0),
            ("result_consent_revision", self.owner.consent_revision),
            ("binding_revision", self.owner.binding_revision),
            ("score", read(&state, "score")),
            ("minimum_score", 2_000_000),
            ("separation", read(&state, "separation")),
            ("minimum_separation", 1),
            ("comparison_complete", read(&state, "comparison_complete")),
        ];
        let mut project = |changes: &[(&str, u64)], named: bool| {
            let mut current = evidence.to_vec();
            for pair in [
                ("current_consent_revision", latest.consent_revision),
                ("consent_current", u64::from(latest.consent_current)),
                ("confirmed_binding", u64::from(latest.binding.is_some())),
                ("current_binding_revision", latest.binding_revision),
            ] {
                if !changes.iter().any(|(key, _)| *key == pair.0) {
                    current.push(pair);
                }
            }
            current.extend_from_slice(changes);
            let eligible = display(&current);
            assert_eq!(eligible, named, "changed evidence: {changes:?}");
            self.check_view(eligible, named);
        };
        project(&[], expected);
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
    }

    fn check_view(&self, eligible: bool, expected: bool) {
        let view = prepare_private_human_face(
            &self.shared,
            &self.shared.identity,
            &self.turn,
            eligible.then(|| self.owner.binding.as_ref().unwrap().1.as_str()),
            self.shared.revision + 1,
        )
        .unwrap()
        .unwrap_or_else(|| self.shared.clone());
        assert_eq!(view.text, self.shared.text);
        if expected {
            assert_ne!(view.identity, self.shared.identity);
        } else {
            assert_eq!(view, self.shared);
        }
        if expected {
            scanout::replace(&self.shared, &view);
        }
        let rows = graphics::headings(view);
        assert_eq!(rows.iter().any(|s| s == "Alex"), expected);
        let position = rows.iter().position(|s| s == &self.text).unwrap();
        assert_eq!(rows[position - 1], if expected { "Alex" } else { "Human" });
    }
}
