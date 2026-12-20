//! Finite chat application state projected as portable Face truth.

use alloc::{format, string::String, vec, vec::Vec};
use conduit_face::{
    Face, FaceAction, FaceActionAvailability, FaceBasis, FaceDisclosure, FaceDisclosureLevel,
    FaceProperty, FacePropertyValue, FaceRelationship, FaceRelationshipKind, FaceRole, FaceSubject,
    FaceText,
};

use crate::{
    BodyChatHistoryItem, BodyChatRole, BodyChatRoleForm, ChatConnectionState, ChatStateRefusal,
};

pub const CHAT_SEND_ACTION: &str = "chat/send";
pub const CHAT_MESSAGE_INPUT: &str = "chat/message-input";
/// Owner-supplied authorship, using the canonical BodyChatRole form's byte.
pub const CHAT_MESSAGE_AUTHOR_ROLE: &str = "chat/author-role";
pub const CHAT_MESSAGE_TARGET: &str = "chat/message-entry";
pub const MAXIMUM_CHAT_MESSAGE_BYTES: u32 = 256;
pub const MAXIMUM_CHAT_HISTORY_ITEMS: usize = 48;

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
    author: Option<BodyChatRole>,
    len: usize,
    bytes: [u8; MAXIMUM_CHAT_REPLY_SEGMENT_BYTES],
    reply: Option<ReplyPosition>,
}

impl RetainedMessage {
    const EMPTY: Self = Self {
        sequence: 0,
        author: None,
        len: 0,
        bytes: [0; MAXIMUM_CHAT_REPLY_SEGMENT_BYTES],
        reply: None,
    };

    fn replace(
        &mut self,
        sequence: u64,
        text: &str,
        author: Option<BodyChatRole>,
        reply: Option<ReplyPosition>,
    ) {
        self.sequence = sequence;
        self.author = author;
        self.reply = reply;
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

#[cfg(feature = "plot-catalog")]
mod reply_wire;
#[cfg(feature = "plot-catalog")]
pub use reply_wire::*;

mod reply_segment;
use reply_segment::ReplyPosition;
pub use reply_segment::*;

mod prepared_face;
pub use prepared_face::PreparedChatFace;

fn author_value(author: BodyChatRole) -> FacePropertyValue {
    FacePropertyValue::Count(u64::from(BodyChatRoleForm::encode(author)[0]))
}

fn connection_text(connection: ChatConnectionState) -> &'static str {
    match connection {
        ChatConnectionState::Connecting => "Connecting",
        ChatConnectionState::Connected => "Connected",
        ChatConnectionState::Disconnected => "Disconnected",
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

    /// Return the original validated text from the admitted receipt.
    pub fn submitted_message<'a>(
        &self,
        delivered: &[u8],
        admitted: &'a conduit_face::FaceInteractionLedger,
    ) -> Result<&'a str, ChatSubmissionRefusal> {
        admitted_chat_message(
            delivered,
            admitted,
            self.configuration.maximum_message_bytes as usize,
        )
    }

    pub fn receive(&mut self, bytes: &[u8]) -> Result<(), ChatStateRefusal> {
        self.receive_with_author(bytes, None)
    }

    /// Record an already committed entry with the Body's typed authorship.
    pub fn receive_authored(
        &mut self,
        entry: &BodyChatHistoryItem,
    ) -> Result<(), ChatStateRefusal> {
        self.receive_authored_text(entry.text().get().as_bytes(), *entry.role())
    }

    /// Record committed text from an exact authored input without copying it first.
    pub fn receive_authored_text(
        &mut self,
        bytes: &[u8],
        author: BodyChatRole,
    ) -> Result<(), ChatStateRefusal> {
        self.receive_with_author(bytes, Some(author))
    }

    fn receive_with_author(
        &mut self,
        bytes: &[u8],
        author: Option<BodyChatRole>,
    ) -> Result<(), ChatStateRefusal> {
        if bytes.is_empty() {
            return Err(ChatStateRefusal::EmptyMessage);
        }
        if bytes.len() > self.configuration.maximum_message_bytes as usize {
            return Err(ChatStateRefusal::OversizeMessage);
        }
        let message =
            core::str::from_utf8(bytes).map_err(|_| ChatStateRefusal::MalformedMessage)?;
        self.record_message(message, author, None)
    }

    fn record_message(
        &mut self,
        message: &str,
        author: Option<BodyChatRole>,
        reply: Option<ReplyPosition>,
    ) -> Result<(), ChatStateRefusal> {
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
        self.messages[slot].replace(self.next_message, message, author, reply);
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
        for message in self.ordered_messages() {
            let identity = format!("chat/message/{}", message.sequence);
            subjects.push(subject(&identity, FaceRole::Item, "Chat message"));
            relationships.push(contains("chat/history", &identity));
            if let Some(author) = message.author {
                properties.push(FaceProperty {
                    subject: identity.clone(),
                    name: CHAT_MESSAGE_AUTHOR_ROLE.into(),
                    value: author_value(author),
                });
            }
            if let Some(reply) = &message.reply {
                properties.push(FaceProperty {
                    subject: identity.clone(),
                    name: CHAT_REPLY_STREAM.into(),
                    value: FacePropertyValue::Text(reply.stream().into()),
                });
                properties.push(FaceProperty {
                    subject: identity.clone(),
                    name: CHAT_REPLY_SEQUENCE.into(),
                    value: FacePropertyValue::Count(reply.sequence.into()),
                });
                if reply.complete {
                    properties.push(FaceProperty {
                        subject: identity.clone(),
                        name: CHAT_REPLY_COMPLETE.into(),
                        value: FacePropertyValue::Count(1),
                    });
                }
            }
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

fn admitted_chat_message<'a>(
    delivered: &[u8],
    admitted: &'a conduit_face::FaceInteractionLedger,
    maximum_bytes: usize,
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
    if argument.value.len() > maximum_bytes {
        return Err(Interaction(R::OversizeValue));
    }
    if argument.value.is_empty() {
        return Err(Interaction(R::ViolatedConstraint));
    }
    core::str::from_utf8(&argument.value).map_err(|_| Interaction(R::ViolatedConstraint))
}

/// Copy the exact admitted message into bounded worker storage.
pub fn copy_admitted_chat_message(
    delivered: &[u8],
    admitted: &conduit_face::FaceInteractionLedger,
    output: &mut [u8],
) -> Result<usize, ChatSubmissionRefusal> {
    let maximum = output.len().min(MAXIMUM_CHAT_MESSAGE_BYTES as usize);
    let bytes = admitted_chat_message(delivered, admitted, maximum)?.as_bytes();
    output[..bytes.len()].copy_from_slice(bytes);
    Ok(bytes.len())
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

/// Preparation specimen covering the maximum retained authored reply rows.
/// Controls realize the maximum six JSON bytes per input byte.
pub fn maximum_wire_specimen(
    configuration: ChatFaceConfiguration,
) -> Result<Face, ChatStateRefusal> {
    let mut state = ChatFaceState::new(configuration)?;
    state.set_connection(ChatConnectionState::Disconnected)?;
    let cap = state.configuration.maximum_history_items;
    state.next_message = u64::MAX - cap as u64;
    let payload = "\u{1}".repeat(MAXIMUM_CHAT_REPLY_SEGMENT_BYTES);
    let stream = "\u{1}".repeat(MAXIMUM_CHAT_REPLY_STREAM_BYTES);
    for _ in 0..cap {
        // This storage specimen covers even combinations that cannot arise in
        // one valid conversation, without relaxing actual admission checks.
        let mut position = ReplyPosition::new(&stream, u32::MAX);
        position.complete = true;
        state.record_message(&payload, Some(BodyChatRole::Body), Some(position))?;
    }
    state.revision = u64::MAX;
    state.face()
}

mod backing;
pub use backing::{chat_preparation_layout, ChatPreparationLayout};
