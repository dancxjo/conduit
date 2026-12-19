//! Finite chat application state projected as portable Face truth.

use alloc::{format, string::String, vec, vec::Vec};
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
    messages: Vec<RetainedMessage>,
    oldest_message: usize,
    message_count: usize,
}

#[derive(Debug, Clone)]
struct RetainedMessage {
    sequence: u64,
    len: usize,
    bytes: [u8; MAXIMUM_CHAT_MESSAGE_BYTES as usize],
}

impl RetainedMessage {
    const EMPTY: Self = Self {
        sequence: 0,
        len: 0,
        bytes: [0; MAXIMUM_CHAT_MESSAGE_BYTES as usize],
    };

    fn replace(&mut self, sequence: u64, text: &str) {
        self.sequence = sequence;
        let len = text.len();
        if len < self.len {
            self.bytes[len..self.len].fill(0);
        }
        self.bytes[..len].copy_from_slice(text.as_bytes());
        self.len = len;
    }

    fn text(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).expect("stored a verified chat message")
    }
}

const CHAT_MESSAGE_ID_CAPACITY: usize = "chat/message/".len() + 20;

struct MessageFaceFields {
    subject: FaceSubject,
    relationship: FaceRelationship,
    text: FaceText,
}

pub struct PreparedChatFace {
    configuration: ChatFaceConfiguration,
    face: Face,
    spare: Vec<MessageFaceFields>,
    base_subjects: usize,
    base_relationships: usize,
    base_text: usize,
    unavailable_action: FaceActionAvailability,
}

impl PreparedChatFace {
    pub fn new(configuration: ChatFaceConfiguration) -> Result<Self, ChatStateRefusal> {
        let empty_state = ChatFaceState::new(configuration.clone())?;
        let mut face = empty_state.face()?;
        let maximum = configuration.maximum_history_items;
        let base_subjects = face.subjects.len();
        let base_relationships = face.relationships.len();
        let base_text = face.text.len();
        face.subjects.reserve_exact(maximum);
        face.relationships.reserve_exact(maximum);
        face.text.reserve_exact(maximum);
        face.text[0]
            .text
            .reserve_exact("Disconnected".len() - "Connecting".len());
        let mut spare = Vec::with_capacity(maximum);
        for _ in 0..maximum {
            spare.push(MessageFaceFields {
                subject: FaceSubject {
                    identity: String::with_capacity(CHAT_MESSAGE_ID_CAPACITY),
                    name: "Chat message".into(),
                    role: FaceRole::Item,
                },
                relationship: FaceRelationship {
                    source: "chat/history".into(),
                    target: String::with_capacity(CHAT_MESSAGE_ID_CAPACITY),
                    kind: FaceRelationshipKind::Contains,
                },
                text: FaceText {
                    subject: String::with_capacity(CHAT_MESSAGE_ID_CAPACITY),
                    text: String::with_capacity(configuration.maximum_message_bytes as usize),
                },
            });
        }
        if let FaceActionAvailability::Unavailable { reason_code, .. } =
            &mut face.actions[0].availability
        {
            reason_code
                .reserve_exact("connection/disconnected".len() - "connection/connecting".len());
        }
        Ok(Self {
            configuration,
            face,
            spare,
            base_subjects,
            base_relationships,
            base_text,
            unavailable_action: FaceActionAvailability::Available,
        })
    }

    pub fn project(&mut self, state: &ChatFaceState) -> Result<&Face, ChatStateRefusal> {
        use core::fmt::Write;
        if self.configuration != state.configuration {
            return Err(ChatStateRefusal::InvalidConfiguration);
        }
        while self.face.subjects.len() - self.base_subjects > state.message_count {
            self.spare.push(MessageFaceFields {
                subject: self.face.subjects.pop().expect("dynamic subject"),
                relationship: self.face.relationships.pop().expect("dynamic relationship"),
                text: self.face.text.pop().expect("dynamic text"),
            });
        }
        while self.face.subjects.len() - self.base_subjects < state.message_count {
            let next = self.spare.pop().expect("prepared message face slot");
            self.face.subjects.push(next.subject);
            self.face.relationships.push(next.relationship);
            self.face.text.push(next.text);
        }
        let status = &mut self.face.text[0].text;
        status.clear();
        status.push_str(connection_text(state.connection));
        set_prepared_action(
            &mut self.face.actions[0].availability,
            state.connection,
            &mut self.unavailable_action,
        );
        for (index, message) in state.ordered_messages().enumerate() {
            let identity = &mut self.face.subjects[self.base_subjects + index].identity;
            identity.clear();
            write!(identity, "chat/message/{}", message.sequence).expect("writing to String");
            let relationship = &mut self.face.relationships[self.base_relationships + index];
            relationship.target.clear();
            relationship.target.push_str(identity);
            let text = &mut self.face.text[self.base_text + index];
            text.subject.clear();
            text.subject.push_str(identity);
            text.text.clear();
            text.text.push_str(message.text());
        }
        self.face.revision = state.revision;
        self.face
            .reseal_prepared()
            .map_err(|_| ChatStateRefusal::InvalidFace)?;
        Ok(&self.face)
    }
}

fn connection_text(connection: ChatConnectionState) -> &'static str {
    match connection {
        ChatConnectionState::Connecting => "Connecting",
        ChatConnectionState::Connected => "Connected",
        ChatConnectionState::Disconnected => "Disconnected",
    }
}

fn set_prepared_action(
    action: &mut FaceActionAvailability,
    connection: ChatConnectionState,
    spare: &mut FaceActionAvailability,
) {
    if matches!(action, FaceActionAvailability::Available)
        != (connection == ChatConnectionState::Connected)
    {
        core::mem::swap(action, spare);
    }
    if let FaceActionAvailability::Unavailable { reason_code, .. } = action {
        reason_code.clear();
        reason_code.push_str(connection_reason(connection).expect("unavailable action"));
    }
}

fn connection_reason(connection: ChatConnectionState) -> Option<&'static str> {
    match connection {
        ChatConnectionState::Connected => None,
        ChatConnectionState::Connecting => Some("connection/connecting"),
        ChatConnectionState::Disconnected => Some("connection/disconnected"),
    }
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
            messages: vec![RetainedMessage::EMPTY; maximum_history_items],
            oldest_message: 0,
            message_count: 0,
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
        let message =
            core::str::from_utf8(bytes).map_err(|_| ChatStateRefusal::MalformedMessage)?;
        let next_message = self
            .next_message
            .checked_add(1)
            .ok_or(ChatStateRefusal::SequenceExhausted)?;
        let next_revision = self
            .revision
            .checked_add(1)
            .ok_or(ChatStateRefusal::SequenceExhausted)?;
        let capacity = self.messages.len();
        let slot = (self.oldest_message + self.message_count) % capacity;
        self.messages[slot].replace(self.next_message, message);
        if self.message_count == capacity {
            self.oldest_message = (self.oldest_message + 1) % capacity;
        } else {
            self.message_count += 1;
        }
        self.next_message = next_message;
        self.revision = next_revision;
        Ok(())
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
            text: connection_text(self.connection).into(),
        }];
        for message in self.ordered_messages() {
            let identity = format!("chat/message/{}", message.sequence);
            subjects.push(subject(&identity, FaceRole::Item, "Chat message"));
            relationships.push(contains("chat/history", &identity));
            text.push(FaceText {
                subject: identity,
                text: message.text().into(),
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
                availability: connection_reason(self.connection)
                    .map_or(FaceActionAvailability::Available, unavailable),
            }],
            vec![FaceDisclosure {
                subject: "chat/document".into(),
                level: FaceDisclosureLevel::Primary,
            }],
        )
        .map_err(|_| ChatStateRefusal::InvalidFace)
    }

    fn ordered_messages(&self) -> impl Iterator<Item = &RetainedMessage> {
        self.messages[self.oldest_message..]
            .iter()
            .chain(self.messages[..self.oldest_message].iter())
            .take(self.message_count)
    }

    pub fn history_len(&self) -> usize {
        self.message_count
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

/// Preparation specimen in the existing canonical schema. It fills the
/// configured message capacity using six-byte JSON escapes per input byte.
pub fn maximum_wire_specimen(
    configuration: ChatFaceConfiguration,
) -> Result<Face, ChatStateRefusal> {
    let mut state = ChatFaceState::new(configuration)?;
    state.set_connection(ChatConnectionState::Disconnected)?;
    let cap = state.configuration.maximum_history_items;
    state.next_message = u64::MAX - cap as u64;
    let payload = [1u8; MAXIMUM_CHAT_MESSAGE_BYTES as usize];
    let maximum = state.configuration.maximum_message_bytes as usize;
    for _ in 0..cap {
        state.receive(&payload[..maximum])?;
    }
    state.revision = u64::MAX;
    state.face()
}

mod backing;
pub use backing::{chat_preparation_layout, ChatPreparationLayout};
