//! Reusable bounded storage for canonical Chat Face projection.
use super::*;

pub(super) struct MessageFaceFields {
    pub(super) subject: FaceSubject,
    pub(super) relationship: FaceRelationship,
    pub(super) text: FaceText,
}

pub struct PreparedChatFace {
    pub(super) configuration: ChatFaceConfiguration,
    pub(super) face: Face,
    pub(super) spare: Vec<MessageFaceFields>,
    pub(super) base_subjects: usize,
    pub(super) base_relationships: usize,
    pub(super) base_text: usize,
    pub(super) base_properties: usize,
    pub(super) spare_authors: Vec<FaceProperty>,
    pub(super) unavailable_action: FaceActionAvailability,
}

impl PreparedChatFace {
    pub fn new(configuration: ChatFaceConfiguration) -> Result<Self, ChatStateRefusal> {
        let empty_state = ChatFaceState::new(configuration.clone())?;
        let mut face = empty_state.face()?;
        let maximum = configuration.maximum_history_items;
        let base_subjects = face.subjects.len();
        let base_relationships = face.relationships.len();
        let base_text = face.text.len();
        let base_properties = face.properties.len();
        face.subjects.reserve_exact(maximum);
        face.relationships.reserve_exact(maximum);
        face.text.reserve_exact(maximum);
        face.properties.reserve_exact(maximum);
        face.text[0]
            .text
            .reserve_exact("Disconnected".len() - "Connecting".len());
        let mut spare = Vec::with_capacity(maximum);
        let mut spare_authors = Vec::with_capacity(maximum);
        for _ in 0..maximum {
            spare_authors.push(FaceProperty {
                subject: String::with_capacity(CHAT_MESSAGE_ID_CAPACITY),
                name: CHAT_MESSAGE_AUTHOR_ROLE.into(),
                value: FacePropertyValue::Count(0),
            });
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
            base_properties,
            spare_authors,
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
        while self.face.properties.len() > self.base_properties {
            self.spare_authors.push(
                self.face
                    .properties
                    .pop()
                    .expect("prepared author property"),
            );
        }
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
            if let Some(author) = message.author {
                let mut property = self.spare_authors.pop().expect("prepared author slot");
                property.subject.clear();
                property.subject.push_str(identity);
                property.value = author_value(author);
                self.face.properties.push(property);
            }
        }
        self.face.revision = state.revision;
        self.face
            .reseal_prepared()
            .map_err(|_| ChatStateRefusal::InvalidFace)?;
        Ok(&self.face)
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
