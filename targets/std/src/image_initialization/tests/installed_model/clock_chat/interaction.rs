//! Route recognized turns against the exact acknowledged Show.
use super::*;

impl JointFace<'_> {
    pub(super) fn recognized(&mut self, question: PreparedTurn) {
        use conduit_face::FaceUtteranceProvenance;
        let clock = self.clock.as_ref().unwrap();
        let chat = self.chat.as_ref().unwrap();
        assert!(!clock.scope().is_retired() && !chat.scope().is_retired());
        let clock = clock.fragment();
        let reader = self.reader.as_mut().unwrap();
        let face = reader.face().clone();
        assert_eq!(face.revision, self.revision);
        let show = reader.show().clone();
        let names = conduit_text::AddressSet::new(&["Pete Oakesworth", "Pete"]).unwrap();
        let turn = question.qualified_turn();
        // Neither a clock reading nor a Chat action may advance the Show
        // without an address or an owner-confirmed current follow-up.
        let other = conduit_text::AddressSet::new(&["Another Body"]).unwrap();
        let sequence = if self.read { 2 } else { 1 };
        let ignored = reader
            .route_encounter(
                &face,
                &show,
                &turn,
                crate::spoken_face_mask::SpokenEncounterTurn {
                    policy: &self.encounter.policy,
                    addresses: if self.read { &names } else { &other },
                    current_follow_up: false,
                },
                sequence,
            )
            .unwrap();
        assert!(matches!(
            ignored,
            SpokenRecognitionInteraction::PerceptionOnly
        ));
        assert!(reader.next_segment().unwrap().is_none());
        let routed = reader
            .route_encounter(
                &face,
                &show,
                &turn,
                crate::spoken_face_mask::SpokenEncounterTurn {
                    policy: &self.encounter.policy,
                    addresses: &names,
                    current_follow_up: self.read,
                },
                sequence,
            )
            .unwrap();
        if matches!(routed, SpokenRecognitionInteraction::PerceptionOnly) {
            return;
        }
        if self.read {
            let SpokenRecognitionInteraction::Chat(action) = routed else {
                panic!("expected Chat")
            };
            assert_eq!(
                action.message().text.trim(),
                "What are you doing right now?"
            );
            assert_eq!(
                action
                    .submit_to_resident_chat(
                        self.chat.as_ref().unwrap(),
                        &face,
                        &show,
                        self.ingress
                    )
                    .unwrap(),
                crate::BodyLiveForeAdmission::Accepted { sequence: 0 }
            );
            self.awaiting = Some(action.message().turn_identity.clone());
            self.terminal.retire();
            return;
        }
        assert!(matches!(
            routed,
            crate::spoken_face_mask::SpokenRecognitionInteraction::Reading(_)
        ));
        let packet = reader.next_segment().unwrap().unwrap();
        assert_eq!(packet.show_id, show.show_id.as_str());
        assert_eq!(packet.face_id, face.identity.as_str());
        assert_eq!(packet.face_revision, face.revision);
        let Some(FaceUtteranceProvenance::Property(source)) = packet.clause_provenance else {
            panic!("missing clock source")
        };
        let property = &face.properties[*source.index() as usize];
        assert_eq!(property.name, "local-time");
        assert!(clock.properties.contains(property));
        let conduit_face::FacePropertyValue::Text(value) = &property.value else {
            panic!("clock did not publish a civil time")
        };
        use chrono::Timelike;
        let minute = chrono::NaiveTime::parse_from_str(value, "%H:%M:%S").unwrap();
        assert_eq!(
            packet.segment.text,
            format!(
                "It is {}:{:02} {}.",
                (minute.hour() + 11) % 12 + 1,
                minute.minute(),
                if minute.hour() < 12 { "AM" } else { "PM" }
            )
        );
        eprintln!("Mask clock segment: {:?}", packet.segment.text);
        // There is no audio sink in this proof. Interrupt the pending reading
        // before admitting another user turn, without claiming PCM completion.
        use crate::spoken_face_mask::{
            SpokenDelivery, SpokenRecognitionInteraction, SpokenTurnOutcome,
        };
        let receipt = reader
            .acknowledge(SpokenDelivery::Cancelled)
            .unwrap()
            .unwrap();
        assert_eq!(receipt.outcome, SpokenTurnOutcome::Cancelled);
        self.read = true;
        if let Some(sender) = &self.input {
            sender.try_send(2).unwrap();
            return;
        }
        self.terminal.retire();
        self.control
            .request_stop(crate::RunControlRequestId::new("joint-read").unwrap())
            .unwrap();
    }
}
