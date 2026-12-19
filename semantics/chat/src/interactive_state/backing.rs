use super::prepared_face::MessageFaceFields;
use super::*;

fn configuration_heap(value: &ChatFaceConfiguration) -> Option<usize> {
    sum([
        value.title.capacity(),
        value.history_label.capacity(),
        value.input_label.capacity(),
        value.submit_label.capacity(),
        value.status_label.capacity(),
    ])
}

fn sum(values: impl IntoIterator<Item = usize>) -> Option<usize> {
    values.into_iter().try_fold(0usize, usize::checked_add)
}

fn vector_heap<T>(value: &Vec<T>) -> Option<usize> {
    value.capacity().checked_mul(core::mem::size_of::<T>())
}

fn availability_heap(value: &FaceActionAvailability) -> Option<usize> {
    match value {
        FaceActionAvailability::Available => Some(0),
        FaceActionAvailability::Unavailable {
            reason_code,
            explanation,
        } => reason_code.capacity().checked_add(explanation.capacity()),
        FaceActionAvailability::Refused { .. } => None,
    }
}

impl ChatFaceState {
    pub fn retained_heap_bytes(&self) -> Option<usize> {
        configuration_heap(&self.configuration)?.checked_add(vector_heap(&self.messages)?)
    }
}

impl PreparedChatFace {
    pub fn retained_heap_bytes(&self) -> Option<usize> {
        let f = &self.face;
        if f.basis != empty_basis()
            || f.basis.sign_ids.capacity() != 0
            || f.interaction_context.basis.capacity() != 0
            || f.composition.capacity() != 0
            || f.temporal_references.capacity() != 0
            || f.temporal_facts.capacity() != 0
        {
            return None;
        }
        // The canonical constructor reserves exactly 64 bytes for the hex
        // content identity and reseal_prepared edits only that storage.
        if f.identity.as_str().len() != 64 {
            return None;
        }
        let mut total = sum([
            configuration_heap(&self.configuration)?,
            64,
            f.interaction_context.identity.capacity(),
            vector_heap(&f.subjects)?,
            vector_heap(&f.relationships)?,
            vector_heap(&f.properties)?,
            vector_heap(&f.text)?,
            vector_heap(&f.actions)?,
            vector_heap(&f.disclosures)?,
            vector_heap(&self.spare)?,
            vector_heap(&self.spare_authors)?,
            vector_heap(&self.spare_reply_streams)?,
            vector_heap(&self.spare_reply_sequences)?,
            vector_heap(&self.spare_reply_completions)?,
            availability_heap(&self.unavailable_action)?,
        ])?;
        for subject in f
            .subjects
            .iter()
            .chain(self.spare.iter().map(|slot| &slot.subject))
        {
            if matches!(subject.role, FaceRole::Semantic(_)) {
                return None;
            }
            total = sum([total, subject.identity.capacity(), subject.name.capacity()])?;
        }
        for relation in f
            .relationships
            .iter()
            .chain(self.spare.iter().map(|slot| &slot.relationship))
        {
            if relation.kind != FaceRelationshipKind::Contains {
                return None;
            }
            total = sum([
                total,
                relation.source.capacity(),
                relation.target.capacity(),
            ])?;
        }
        for property in f
            .properties
            .iter()
            .chain(&self.spare_authors)
            .chain(&self.spare_reply_streams)
            .chain(&self.spare_reply_sequences)
            .chain(&self.spare_reply_completions)
        {
            let value_bytes = match &property.value {
                FacePropertyValue::Count(_) => 0,
                FacePropertyValue::Text(text) if property.name == CHAT_REPLY_STREAM => {
                    text.capacity()
                }
                _ => return None,
            };
            total = sum([
                total,
                property.subject.capacity(),
                property.name.capacity(),
                value_bytes,
            ])?;
        }
        for text in f
            .text
            .iter()
            .chain(self.spare.iter().map(|slot| &slot.text))
        {
            total = sum([total, text.subject.capacity(), text.text.capacity()])?;
        }
        for disclosure in &f.disclosures {
            total = total.checked_add(disclosure.subject.capacity())?;
        }
        for action in &f.actions {
            total = sum([
                total,
                action.identity.capacity(),
                action.intent.capacity(),
                action.target.capacity(),
                action.name.capacity(),
                vector_heap(&action.arguments)?,
                availability_heap(&action.availability)?,
            ])?;
            for argument in &action.arguments {
                total = sum([
                    total,
                    argument.name.capacity(),
                    argument.value_name.capacity(),
                    argument.contract.retained_backing_bytes()?,
                ])?;
            }
        }
        Some(total)
    }
}

/// Borrowed planning dimensions for this exact native Chat Face family.
#[derive(Debug, PartialEq, Eq)]
pub struct ChatPreparationLayout {
    pub retained_heap_bound: usize,
    pub preparation_peak_bound: usize,
    pub wire_bound: usize,
}

pub fn chat_preparation_layout(
    label_bytes: [usize; 5],
    maximum_message_bytes: usize,
    maximum_history_items: usize,
) -> Option<ChatPreparationLayout> {
    use core::mem::size_of;
    let [_, _, input, _, _] = label_bytes;
    if label_bytes
        .into_iter()
        .any(|len| len == 0 || len > conduit_face::MAX_FACE_TEXT_BYTES)
        || maximum_message_bytes == 0
        || maximum_message_bytes > MAXIMUM_CHAT_MESSAGE_BYTES as usize
        || maximum_history_items == 0
        || maximum_history_items > MAXIMUM_CHAT_HISTORY_ITEMS
    {
        return None;
    }
    let label_total = sum(label_bytes)?;
    // All JSON escaping consumes at most six bytes per source byte. The
    // input label appears in both the subject name and action argument.
    // The static envelope covers the canonical Face schema and fixed fields;
    // per item covers four maximum-width message IDs, author metadata and fixed JSON syntax.
    let wire_bound = sum([
        4096,
        label_total.checked_add(input)?.checked_mul(6)?,
        maximum_history_items.checked_mul(960usize.checked_add(
            (MAXIMUM_CHAT_REPLY_SEGMENT_BYTES + MAXIMUM_CHAT_REPLY_STREAM_BYTES).checked_mul(6)?,
        )?)?,
    ])?
    .min(conduit_face::MAX_FACE_TOTAL_BYTES);
    // Three copies of each name (history configuration, workspace
    // configuration, Face), plus the action argument's input label.
    let label_storage = label_total.checked_mul(3)?.checked_add(input)?;
    // This envelope also covers bounded identity strings, the single action
    // contract, and static vectors from canonical Face construction.
    let slot = sum([
        size_of::<RetainedMessage>(),
        size_of::<MessageFaceFields>(),
        size_of::<FaceSubject>(),
        size_of::<FaceRelationship>(),
        size_of::<FaceText>(),
        8 * size_of::<FaceProperty>(),
        7 * CHAT_MESSAGE_ID_CAPACITY,
        CHAT_MESSAGE_AUTHOR_ROLE.len(),
        CHAT_REPLY_STREAM.len(),
        CHAT_REPLY_SEQUENCE.len(),
        CHAT_REPLY_COMPLETE.len(),
        MAXIMUM_CHAT_REPLY_STREAM_BYTES,
        "chat/history".len(),
        "Chat message".len(),
        MAXIMUM_CHAT_REPLY_SEGMENT_BYTES,
    ])?;
    let retained_heap_bound = sum([
        wire_bound,
        4096,
        label_storage,
        maximum_history_items.checked_mul(slot)?,
    ])?;
    // Peak prep allows the maximum specimen and construction scratch to
    // coexist with a complete workspace. Runtime owns only the retained part.
    let preparation_peak_bound = retained_heap_bound.checked_mul(3)?;
    Some(ChatPreparationLayout {
        retained_heap_bound,
        preparation_peak_bound,
        wire_bound,
    })
}
