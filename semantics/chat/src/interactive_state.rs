//! Finite chat application state projected as portable Face truth.

use alloc::{collections::VecDeque, format, string::String, vec, vec::Vec};
use conduit_face::{
    Face, FaceAction, FaceActionAvailability, FaceBasis, FaceDisclosure, FaceDisclosureLevel,
    FaceProperty, FacePropertyValue, FaceRelationship, FaceRelationshipKind, FaceRole, FaceSubject,
    FaceText,
};

use crate::{
    committed_reply_property, BodyChatReplySegment, BodyChatRole, ChatConnectionState,
    ChatStateRefusal, CHAT_MESSAGE_AUTHOR_PROPERTY,
};

pub const CHAT_SEND_ACTION: &str = "chat/send";
pub const CHAT_MESSAGE_INPUT: &str = "chat/message-input";
pub const CHAT_MESSAGE_TARGET: &str = "chat/message-entry";
pub const MAXIMUM_CHAT_MESSAGE_BYTES: u32 = 256;
pub const MAXIMUM_CHAT_HISTORY_ITEMS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatSubmissionRefusal {
    NoAdmittedInteraction,
    DifferentAdmittedInteraction,
    Interaction(conduit_face::FaceInteractionRefusal),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatFaceConfiguration {
    pub title: String,
    pub history_label: String,
    pub input_label: String,
    pub submit_label: String,
    pub status_label: String,
    pub maximum_message_bytes: u32,
    pub maximum_history_items: usize,
}

#[derive(Debug, Clone)]
pub struct ChatFaceState {
    configuration: ChatFaceConfiguration,
    connection: ChatConnectionState,
    revision: u64,
    next_message: u64,
    messages: VecDeque<MessageRow>,
    latest_reply_segment: Option<(u64, u16)>,
    latest_committed_human: Option<String>,
    committed_turn: u64,
    closed_body_reply_stream: bool,
}

#[derive(Debug, Clone)]
enum MessageRow {
    Message {
        sequence: u64,
        author: Option<BodyChatRole>,
        committed_turn: Option<String>,
        text: String,
    },
    Reply {
        segment: BodyChatReplySegment,
        in_reply_to: Option<String>,
    },
}

impl ChatFaceConfiguration {
    pub fn validate(&self) -> Result<(), ChatStateRefusal> {
        if self.title.is_empty()
            || self.history_label.is_empty()
            || self.input_label.is_empty()
            || self.submit_label.is_empty()
            || self.status_label.is_empty()
            || self.maximum_message_bytes == 0
            || self.maximum_message_bytes > MAXIMUM_CHAT_MESSAGE_BYTES
            || self.maximum_history_items == 0
            || self.maximum_history_items > MAXIMUM_CHAT_HISTORY_ITEMS
        {
            return Err(ChatStateRefusal::InvalidConfiguration);
        }
        Ok(())
    }
}

impl ChatFaceState {
    pub fn new(configuration: ChatFaceConfiguration) -> Result<Self, ChatStateRefusal> {
        configuration.validate()?;
        let maximum_history_items = configuration.maximum_history_items;
        Ok(Self {
            configuration,
            connection: ChatConnectionState::Connecting,
            revision: 1,
            next_message: 0,
            messages: VecDeque::with_capacity(maximum_history_items),
            latest_reply_segment: None,
            latest_committed_human: None,
            committed_turn: 0,
            closed_body_reply_stream: false,
        })
    }

    pub fn set_connection(
        &mut self,
        connection: ChatConnectionState,
    ) -> Result<(), ChatStateRefusal> {
        if self.connection != connection {
            self.connection = connection;
            self.bump_revision()?;
        }
        Ok(())
    }

    /// Project text after the Mask validates the interaction against its Show.
    /// The admitted queue supplies the original argument bytes and bounds the lifetime.
    pub fn submitted_message<'a>(
        &self,
        delivered: &[u8],
        admitted: &'a conduit_face::FaceInteractionLedger,
    ) -> Result<&'a str, ChatSubmissionRefusal> {
        use conduit_face::FaceInteractionRefusal as R;
        use ChatSubmissionRefusal::Interaction;
        let original = admitted
            .front()
            .ok_or(ChatSubmissionRefusal::NoAdmittedInteraction)?;
        if !original.matches_encoding(delivered) {
            return Err(ChatSubmissionRefusal::DifferentAdmittedInteraction);
        }
        if original.action_id != CHAT_SEND_ACTION {
            return Err(Interaction(R::UnknownAction));
        }
        if original.target != CHAT_MESSAGE_TARGET {
            return Err(Interaction(R::WrongTarget));
        }
        let [argument] = original.arguments.as_slice() else {
            return Err(Interaction(if original.arguments.is_empty() {
                R::MissingArgument
            } else {
                R::UnknownArgument
            }));
        };
        if argument.name != CHAT_MESSAGE_INPUT {
            return Err(Interaction(R::UnknownArgument));
        }
        if argument.value_kind != conduit_face::UTF8_TEXT_VALUE_KIND {
            return Err(Interaction(R::WrongValueKind));
        }
        if argument.value.len() > self.configuration.maximum_message_bytes as usize {
            return Err(Interaction(R::OversizeValue));
        }
        if argument.value.is_empty() {
            return Err(Interaction(R::ViolatedConstraint));
        }
        core::str::from_utf8(&argument.value).map_err(|_| Interaction(R::ViolatedConstraint))
    }

    pub fn receive(&mut self, bytes: &[u8]) -> Result<(), ChatStateRefusal> {
        self.receive_message(None, None, bytes)
    }

    pub fn receive_from(
        &mut self,
        author: BodyChatRole,
        bytes: &[u8],
    ) -> Result<(), ChatStateRefusal> {
        self.receive_message(Some(author), None, bytes)
    }

    pub fn receive_committed_human(
        &mut self,
        turn_identity: &str,
        bytes: &[u8],
    ) -> Result<(), ChatStateRefusal> {
        validate_turn_identity(turn_identity)?;
        if self.body_reply_pending()
            || self.latest_committed_human.as_deref() == Some(turn_identity)
            || (self.committed_turn == 0 && self.latest_reply_segment.is_some())
        {
            return Err(ChatStateRefusal::ReplyOutOfOrder);
        }
        let next = self
            .committed_turn
            .checked_add(1)
            .ok_or(ChatStateRefusal::SequenceExhausted)?;
        self.receive_message(Some(BodyChatRole::Human), Some(turn_identity.into()), bytes)?;
        self.committed_turn = next;
        self.latest_committed_human = Some(turn_identity.into());
        self.closed_body_reply_stream = false;
        Ok(())
    }

    pub fn body_reply_pending(&self) -> bool {
        self.latest_committed_human.is_some() && !self.closed_body_reply_stream
    }

    pub fn latest_committed_human(&self) -> Option<&str> {
        self.latest_committed_human.as_deref()
    }

    fn receive_message(
        &mut self,
        author: Option<BodyChatRole>,
        committed_turn: Option<String>,
        bytes: &[u8],
    ) -> Result<(), ChatStateRefusal> {
        if bytes.is_empty() {
            return Err(ChatStateRefusal::EmptyMessage);
        }
        if bytes.len() > self.configuration.maximum_message_bytes as usize {
            return Err(ChatStateRefusal::OversizeMessage);
        }
        let text = core::str::from_utf8(bytes)
            .map_err(|_| ChatStateRefusal::MalformedMessage)?
            .into();
        let sequence = self.next_message;
        let next = sequence
            .checked_add(1)
            .ok_or(ChatStateRefusal::SequenceExhausted)?;
        self.push(MessageRow::Message {
            sequence,
            author,
            committed_turn,
            text,
        })?;
        self.next_message = next;
        Ok(())
    }

    /// Admit only the next committed element of the current turn, or the
    /// first element of a newer turn. Publication is independent of playback.
    pub fn receive_reply_segment(
        &mut self,
        segment: BodyChatReplySegment,
    ) -> Result<(), ChatStateRefusal> {
        if self.latest_committed_human.is_some() {
            return Err(ChatStateRefusal::ReplyOutOfOrder);
        }
        self.receive_reply(segment, None)
    }

    /// Record a normal close of the committed reply Flow. This asserts
    /// semantic completion only and carries no acoustic acknowledgement.
    pub fn finish_body_reply_stream(&mut self) -> Result<(), ChatStateRefusal> {
        if self.latest_committed_human.is_none() || self.closed_body_reply_stream {
            return Err(ChatStateRefusal::ReplyOutOfOrder);
        }
        self.bump_revision()?;
        self.closed_body_reply_stream = true;
        Ok(())
    }

    pub fn receive_reply_for_current_turn(
        &mut self,
        segment: BodyChatReplySegment,
    ) -> Result<(), ChatStateRefusal> {
        if self.closed_body_reply_stream || *segment.turn() != self.committed_turn {
            return Err(ChatStateRefusal::ReplyOutOfOrder);
        }
        let identity = self
            .latest_committed_human
            .clone()
            .ok_or(ChatStateRefusal::ReplyOutOfOrder)?;
        self.receive_reply(segment, Some(identity))
    }

    fn receive_reply(
        &mut self,
        segment: BodyChatReplySegment,
        in_reply_to: Option<String>,
    ) -> Result<(), ChatStateRefusal> {
        let identity = (*segment.turn(), *segment.index());
        let expected = match self.latest_reply_segment {
            Some((turn, index)) if turn == identity.0 => identity.1 == index + 1,
            Some((turn, _)) => identity.0 > turn && identity.1 == 0,
            None => identity.1 == 0,
        };
        if !expected {
            return Err(ChatStateRefusal::ReplyOutOfOrder);
        }
        self.push(MessageRow::Reply {
            segment,
            in_reply_to,
        })?;
        self.latest_reply_segment = Some(identity);
        Ok(())
    }

    fn push(&mut self, row: MessageRow) -> Result<(), ChatStateRefusal> {
        self.bump_revision()?;
        if self.messages.len() == self.configuration.maximum_history_items {
            self.messages.pop_front();
        }
        self.messages.push_back(row);
        Ok(())
    }

    pub fn face(&self) -> Result<Face, ChatStateRefusal> {
        self.project_face(None)
    }

    pub fn face_for_body(
        &self,
        context: &conduit_body::BodyConversationContext,
    ) -> Result<Face, ChatStateRefusal> {
        self.project_face(Some(context))
    }

    fn project_face(
        &self,
        body: Option<&conduit_body::BodyConversationContext>,
    ) -> Result<Face, ChatStateRefusal> {
        let mut subjects = vec![
            subject(
                "chat/document",
                FaceRole::Document,
                &self.configuration.title,
            ),
            subject(
                "chat/history",
                FaceRole::Collection,
                &self.configuration.history_label,
            ),
            subject(
                CHAT_MESSAGE_TARGET,
                FaceRole::TextEntry,
                &self.configuration.input_label,
            ),
            subject(
                "chat/status",
                FaceRole::Status,
                &self.configuration.status_label,
            ),
        ];
        let mut relationships = vec![
            contains("chat/document", "chat/history"),
            contains("chat/document", CHAT_MESSAGE_TARGET),
            contains("chat/document", "chat/status"),
        ];
        let mut text = vec![FaceText {
            subject: "chat/status".into(),
            text: match self.connection {
                ChatConnectionState::Connecting => "Connecting",
                ChatConnectionState::Connected if self.body_reply_pending() => "Reply pending",
                ChatConnectionState::Connected => "Connected",
                ChatConnectionState::Disconnected => "Disconnected",
            }
            .into(),
        }];
        let mut properties = vec![
            FaceProperty {
                subject: "chat/history".into(),
                name: "maximum-items".into(),
                value: FacePropertyValue::Count(self.configuration.maximum_history_items as u64),
            },
            FaceProperty {
                subject: CHAT_MESSAGE_TARGET.into(),
                name: "maximum-bytes".into(),
                value: FacePropertyValue::Count(self.configuration.maximum_message_bytes.into()),
            },
        ];
        let mut disclosures = vec![FaceDisclosure {
            subject: "chat/document".into(),
            level: FaceDisclosureLevel::Primary,
        }];
        if let Some(body) = body {
            let identity = format!("body/{}", body.body_id.as_str());
            subjects.push(subject(&identity, FaceRole::Body, &body.display_name));
            relationships.push(contains("chat/document", &identity));
            properties.push(FaceProperty {
                subject: identity.clone(),
                name: conduit_face::BODY_CANONICAL_NAME_PROPERTY.into(),
                value: FacePropertyValue::Text(body.display_name.clone()),
            });
            disclosures.push(FaceDisclosure {
                subject: identity,
                level: FaceDisclosureLevel::Primary,
            });
        }
        if let Some(turn) = &self.latest_committed_human {
            properties.push(crate::reply_state_property(
                turn,
                self.closed_body_reply_stream,
            ));
        }
        for row in &self.messages {
            let identity = match row {
                MessageRow::Message { sequence, .. } => format!("chat/message/{sequence}"),
                MessageRow::Reply { segment, .. } => crate::reply_segment_subject(segment),
            };
            let (author, content, turn) = match row {
                MessageRow::Message {
                    author,
                    text,
                    committed_turn,
                    ..
                } => (
                    *author,
                    text.clone(),
                    committed_turn
                        .as_ref()
                        .map(|turn| (crate::CHAT_COMMITTED_HUMAN_TURN_PROPERTY, turn)),
                ),
                MessageRow::Reply {
                    segment,
                    in_reply_to,
                } => {
                    properties.push(committed_reply_property(&identity, segment)?);
                    (
                        Some(BodyChatRole::Body),
                        segment.text().clone(),
                        in_reply_to
                            .as_ref()
                            .map(|turn| (crate::CHAT_REPLY_TO_TURN_PROPERTY, turn)),
                    )
                }
            };
            if let Some((name, turn)) = turn {
                properties.push(FaceProperty {
                    subject: identity.clone(),
                    name: name.into(),
                    value: FacePropertyValue::Identity(turn.clone()),
                });
            }
            let label = match author {
                Some(BodyChatRole::Body) => "Body",
                Some(BodyChatRole::Human) => crate::committed_human::SHARED_HUMAN_LABEL,
                None => "Chat message",
            };
            if let Some(author) = author {
                properties.push(FaceProperty {
                    subject: identity.clone(),
                    name: CHAT_MESSAGE_AUTHOR_PROPERTY.into(),
                    value: FacePropertyValue::Identity(
                        match author {
                            BodyChatRole::Body => "chat/author/body",
                            BodyChatRole::Human => "chat/author/human",
                        }
                        .into(),
                    ),
                });
            }
            subjects.push(subject(&identity, FaceRole::Item, label));
            relationships.push(contains("chat/history", &identity));
            text.push(FaceText {
                subject: identity,
                text: content,
            });
        }
        Face::new_with_semantics(
            self.revision,
            empty_basis(),
            subjects,
            relationships,
            properties,
            text,
            vec![FaceAction {
                identity: CHAT_SEND_ACTION.into(),
                intent: CHAT_SEND_ACTION.into(),
                target: CHAT_MESSAGE_TARGET.into(),
                name: self.configuration.submit_label.clone(),
                arguments: vec![conduit_face::FaceActionArgument::text(
                    CHAT_MESSAGE_INPUT.into(),
                    self.configuration.input_label.clone(),
                    1,
                    self.configuration.maximum_message_bytes,
                )
                .expect("checked chat configuration has a finite text contract")],
                disclosure: FaceDisclosureLevel::CurrentAction,
                availability: match self.connection {
                    ChatConnectionState::Connected if self.body_reply_pending() => {
                        unavailable("chat/reply-pending")
                    }
                    ChatConnectionState::Connected => FaceActionAvailability::Available,
                    ChatConnectionState::Connecting => unavailable("connection/connecting"),
                    ChatConnectionState::Disconnected => unavailable("connection/disconnected"),
                },
            }],
            disclosures,
        )
        .map_err(|_| ChatStateRefusal::InvalidFace)
    }

    pub fn history_len(&self) -> usize {
        self.messages.len()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn bump_revision(&mut self) -> Result<(), ChatStateRefusal> {
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(ChatStateRefusal::SequenceExhausted)?;
        Ok(())
    }
}

fn subject(identity: &str, role: FaceRole, name: &str) -> FaceSubject {
    FaceSubject {
        identity: identity.into(),
        role,
        name: name.into(),
    }
}

fn contains(source: &str, target: &str) -> FaceRelationship {
    FaceRelationship {
        source: source.into(),
        target: target.into(),
        kind: FaceRelationshipKind::Contains,
    }
}

fn unavailable(reason_code: &str) -> FaceActionAvailability {
    FaceActionAvailability::Unavailable {
        reason_code: reason_code.into(),
        explanation: "The semantic chat connection is not available.".into(),
    }
}

fn empty_basis() -> FaceBasis {
    FaceBasis {
        body_id: None,
        wake_id: None,
        source_document_id: None,
        checked_plot_id: None,
        expanded_plot_id: None,
        plan_id: None,
        active_play_id: None,
        sign_ids: Vec::new(),
    }
}

pub(crate) fn validate_turn_identity(identity: &str) -> Result<(), ChatStateRefusal> {
    if identity.is_empty() || identity.len() > conduit_face::MAX_FACE_ID_BYTES {
        return Err(ChatStateRefusal::MalformedMessage);
    }
    Ok(())
}
