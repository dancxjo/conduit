//! The Mask Show is a checked fixture. The Body publication and ingress are live.
use crate as host;
#[path = "../../../../tests/committed_chat_face_stream/controlled_action.rs"]
pub(super) mod controlled;
use conduit_face::{
    BodyFace, FaceContext, FaceContribution, FaceContributionRole, FaceFocus, FaceInteraction,
    FaceInteractionArgument, FaceNames, MaskShow, UTF8_TEXT_VALUE_KIND,
};

pub(super) struct Replies<'a> {
    pub(super) body: &'a conduit_body::Body,
    pub(super) wake: &'a std::sync::OnceLock<conduit_body::Wake>,
    pub(super) turns: [String; 2],
    pub(super) previous: Option<(
        crate::body_execution::CommittedFaceContribution,
        conduit_face::Face,
        MaskShow,
        FaceInteraction,
    )>,
    pub(super) revision: u64,

    pub(super) ingress: &'a crate::BodyLiveForeQueue,
    pub(super) control: &'a crate::RunControl,
    pub(super) play: Option<conduit_body::BodyPlayIdentity>,
    pub(super) recognized_follow_up: Option<controlled::PreparedTurn>,
    pub(super) submitted: u16,
    pub(super) closed: u16,
    pub(super) replies: [String; 2],
    pub(super) sent_at: Option<std::time::Instant>,
    pub(super) first_text: Option<std::time::Duration>,
}

impl crate::body_execution::BodyFaceContributionObserver for Replies<'_> {
    fn contribute(
        &mut self,
        committed: crate::body_execution::CommittedFaceContribution,
    ) -> Result<(), crate::body_execution::ReturnedFaceContribution> {
        let play = self
            .play
            .get_or_insert_with(|| committed.scope().body_play().clone());
        assert_eq!(play, committed.scope().body_play());
        let fragment = committed.fragment();
        let closed = fragment
            .properties
            .iter()
            .find_map(|property| {
                if property.name != conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY {
                    return None;
                }
                let conduit_face::FacePropertyValue::Identity(identity) = &property.value else {
                    panic!("closed reply must retain its accepted human turn identity");
                };
                Some(
                    self.turns
                        .iter()
                        .position(|turn| turn == identity)
                        .expect("unexpected committed turn") as u16
                        + 1,
                )
            })
            .unwrap_or(0);
        if let Some(sent) = self.sent_at {
            let turn = &self.turns[usize::from(self.submitted - 1)];
            let mut text = fragment.text.iter().filter(|text| {
                !text.text.trim().is_empty() && fragment.properties.iter().any(|property| {
                    property.subject == text.subject
                        && property.name == "chat/reply-to-turn"
                        && matches!(&property.value, conduit_face::FacePropertyValue::Identity(value) if value == turn)
                })
            }).map(|text| text.text.as_str()).peekable();
            if self.first_text.is_none() && text.peek().is_some() {
                self.first_text = Some(sent.elapsed());
            }
            if closed > self.closed {
                assert_eq!(closed, self.submitted);
                let elapsed = sent.elapsed();
                let reply = text.collect::<Vec<_>>().join(" ");
                eprintln!(
                    "Chat {closed} first committed text {:?}, closed {elapsed:?}, reply {reply:?}",
                    self.first_text
                        .take()
                        .expect("reply closed without committed text")
                );
                self.replies[usize::from(closed - 1)] = reply;
                self.closed = closed;
                self.sent_at = None;
            }
        } else if self.closed == 2 {
            return Ok(());
        }
        if self.closed == 2 {
            self.control
                .request_stop(crate::RunControlRequestId::new("chat-proof-two-replies").unwrap())
                .unwrap();
        } else if self.closed == self.submitted {
            let wording = ["What is your full name?", "What are you doing right now?"];
            let index = usize::from(self.submitted);
            self.revision += 1;
            let face = BodyFace::project_with_names(
                self.body,
                Some(self.wake.get().expect("owner acknowledged start")),
                self.revision,
                FaceContext::Overview,
                FaceFocus::Body,
                vec![FaceContribution::from_face(
                    FaceContributionRole::Foreground,
                    fragment.clone(),
                )],
                FaceNames {
                    body_name: Some("Pete Oakesworth"),
                    resident_plots: &[],
                },
            )
            .unwrap()
            .face;
            assert!(self.ingress.admits_resident_chat(&committed));
            let show = crate::spoken_face_mask::available_mask_show(&face);
            if let Some((old, old_face, old_show, old_action)) = self.previous.take() {
                assert!(!self.ingress.admits_resident_chat(&old));
                assert!(self
                    .ingress
                    .submit_resident_chat_action(&old, &old_face, &old_show, &old_action)
                    .is_err());
                assert!(self
                    .ingress
                    .submit_resident_chat_action(&committed, &old_face, &old_show, &old_action)
                    .is_err());
                assert!(self
                    .ingress
                    .submit_resident_chat_action(&committed, &face, &old_show, &old_action)
                    .is_err());
                assert!(self
                    .ingress
                    .submit_resident_chat_action(&committed, &face, &show, &old_action)
                    .is_err());
                if let Some(turn) = self.recognized_follow_up.take() {
                    let action = turn.action(&face, &show, self.submitted.into()).unwrap();
                    assert_eq!(action.message().text.trim(), wording[index]);
                    assert!(action
                        .submit_to_resident_chat(&committed, &face, &old_show, self.ingress)
                        .is_err());
                    self.turns[index] = action.message().turn_identity.clone();
                    assert_ne!(
                        self.turns[index],
                        format!(
                            "face-interaction/{}/turn",
                            action.interaction().identity.as_str()
                        )
                    );
                    self.sent_at = Some(std::time::Instant::now());
                    assert_eq!(
                        action
                            .submit_to_resident_chat(&committed, &face, &show, self.ingress)
                            .unwrap(),
                        crate::BodyLiveForeAdmission::Accepted { sequence: 1 }
                    );
                    assert!(!self.ingress.admits_resident_chat(&committed));
                    assert!(action
                        .submit_to_resident_chat(&committed, &face, &show, self.ingress)
                        .is_err());
                    self.submitted += 1;
                    return Ok(());
                }
            }
            let action = FaceInteraction::new(
                &face,
                &show,
                conduit_chat::CHAT_SEND_ACTION,
                conduit_chat::CHAT_MESSAGE_TARGET,
                vec![FaceInteractionArgument {
                    name: conduit_chat::CHAT_MESSAGE_INPUT.into(),
                    value_kind: UTF8_TEXT_VALUE_KIND.into(),
                    value: wording[index].as_bytes().to_vec(),
                }],
                self.revision,
            )
            .unwrap();
            self.turns[index] = format!("face-interaction/{}/turn", action.identity.as_str());
            self.sent_at = Some(std::time::Instant::now());
            assert_eq!(
                self.ingress
                    .submit_resident_chat_action(&committed, &face, &show, &action)
                    .unwrap(),
                crate::BodyLiveForeAdmission::Accepted {
                    sequence: self.submitted.into()
                }
            );
            assert!(!self.ingress.admits_resident_chat(&committed));
            assert!(self
                .ingress
                .submit_resident_chat_action(&committed, &face, &show, &action)
                .is_err());
            self.previous = Some((committed, face, show, action));
            self.submitted += 1;
        }
        Ok(())
    }
}
