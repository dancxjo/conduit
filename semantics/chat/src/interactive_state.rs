//! Finite chat application state projected as portable Face truth.

use alloc::{collections::VecDeque, format, string::String, vec, vec::Vec};
use conduit_face::{
    Face, FaceAction, FaceActionAvailability, FaceBasis, FaceDisclosure, FaceDisclosureLevel,
    FaceProperty, FacePropertyValue, FaceRelationship, FaceRelationshipKind, FaceRole, FaceSubject,
    FaceText,
};

use crate::{ChatConnectionState, ChatStateRefusal};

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
    messages: VecDeque<(u64, String)>,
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
        if bytes.is_empty() {
            return Err(ChatStateRefusal::EmptyMessage);
        }
        if bytes.len() > self.configuration.maximum_message_bytes as usize {
            return Err(ChatStateRefusal::OversizeMessage);
        }
        let message = core::str::from_utf8(bytes)
            .map_err(|_| ChatStateRefusal::MalformedMessage)?
            .into();
        let sequence = self.next_message;
        self.next_message = self
            .next_message
            .checked_add(1)
            .ok_or(ChatStateRefusal::SequenceExhausted)?;
        if self.messages.len() == self.configuration.maximum_history_items {
            self.messages.pop_front();
        }
        self.messages.push_back((sequence, message));
        self.bump_revision()
    }

    pub fn face(&self) -> Result<Face, ChatStateRefusal> {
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
                ChatConnectionState::Connected => "Connected",
                ChatConnectionState::Disconnected => "Disconnected",
            }
            .into(),
        }];
        for (sequence, message) in &self.messages {
            let identity = format!("chat/message/{sequence}");
            subjects.push(subject(&identity, FaceRole::Item, "Chat message"));
            relationships.push(contains("chat/history", &identity));
            text.push(FaceText {
                subject: identity,
                text: message.clone(),
            });
        }
        Face::new_with_semantics(
            self.revision,
            empty_basis(),
            subjects,
            relationships,
            vec![
                FaceProperty {
                    subject: "chat/history".into(),
                    name: "maximum-items".into(),
                    value: FacePropertyValue::Count(
                        self.configuration.maximum_history_items as u64,
                    ),
                },
                FaceProperty {
                    subject: CHAT_MESSAGE_TARGET.into(),
                    name: "maximum-bytes".into(),
                    value: FacePropertyValue::Count(
                        self.configuration.maximum_message_bytes.into(),
                    ),
                },
            ],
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
                    ChatConnectionState::Connected => FaceActionAvailability::Available,
                    ChatConnectionState::Connecting => unavailable("connection/connecting"),
                    ChatConnectionState::Disconnected => unavailable("connection/disconnected"),
                },
            }],
            vec![FaceDisclosure {
                subject: "chat/document".into(),
                level: FaceDisclosureLevel::Primary,
            }],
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
