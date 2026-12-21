//! Installed projection of committed conversation streams to a shared Chat Face.
use super::back::{BackBudget, BackFactory, InstalledBack};
use super::episode_loop_back::{exact_pure_gear, fail};
use conduit_chat::{
    decode_body_conversation_context, BodyChatReplySegment, ChatConnectionState,
    ChatFaceConfiguration, ChatFaceState, MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
};
use conduit_core::PlannedGear;
use conduit_face::FaceBasis;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    FailureCode, HostedValueStore, PortId,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::COMMITTED_CHAT_FACE_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static TURN_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::COMMITTED_CHAT_TURNS_FACE_IMPLEMENTATION,
    budget,
    prepare,
};

const HUMAN: PortId = PortId(0);
const REPLY: PortId = PortId(1);
const CONTEXT: PortId = PortId(2);
const FACE: PortId = PortId(0);

#[derive(Clone)]
struct Conversation {
    chat: ChatFaceState,
    turn: u16,
    repeated: bool,
    owner: Option<(conduit_body::BodyId, conduit_body::WakeId)>,
    stream: Option<String>,
    closed: [bool; 2],
}

pub(super) struct CommittedChatFaceBack {
    current: Conversation,
    staged: Option<Conversation>,
    encoded: Vec<u8>,
}

impl<const PORTS: usize> StepBack<PORTS> for CommittedChatFaceBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        self.encoded.clear();
        let waiting_for_reply = self.current.repeated && self.current.chat.body_reply_pending();
        let input = [HUMAN, REPLY]
            .into_iter()
            .filter(|port| *port != HUMAN || !waiting_for_reply)
            .find_map(|port| bytes.input(port).map(|value| (port, value)));
        let closes_reply = io.input_closed(REPLY) && !self.current.closed[usize::from(REPLY.0)];
        if closes_reply && waiting_for_reply && input.is_none() {
            return fail(FailureCode::InvalidLifecycle, 2);
        }
        let published_close = if self.current.repeated {
            [HUMAN, REPLY]
                .into_iter()
                .find(|port| !self.current.closed[usize::from(port.0)] && io.input_closed(*port))
        } else if closes_reply && self.current.chat.latest_committed_human().is_some() {
            Some(REPLY)
        } else {
            None
        };
        let publishes_initial = self.current.repeated && self.current.owner.is_none();
        if input.is_some() || published_close.is_some() || publishes_initial {
            if !io.output_ready(FACE) {
                return StepOutcome::Await;
            }
            let Some(context) = bytes.input(CONTEXT) else {
                return StepOutcome::Await;
            };
            let Ok(context) = decode_body_conversation_context(context) else {
                return fail(FailureCode::InvalidInput, 1);
            };
            let mut staged = self.current.clone();
            let owner = (context.body_id.clone(), context.wake_id.clone());
            if staged
                .owner
                .as_ref()
                .is_some_and(|current| current != &owner)
            {
                return fail(FailureCode::InvalidInput, 4);
            }
            staged.owner = Some(owner);
            let revised = if let Some((port, value)) = input {
                staged.admit(port, value)
            } else if let Some(port) = published_close {
                staged.closed[usize::from(port.0)] = true;
                if staged.repeated {
                    Ok(())
                } else {
                    staged.chat.finish_body_reply_stream()
                }
            } else {
                Ok(())
            };
            if revised.is_err() || staged.revise_connection().is_err() {
                return fail(FailureCode::InvalidInput, 2);
            }
            let Ok(chat_face) = staged.chat.face_for_body(&context) else {
                return fail(FailureCode::InvalidInput, 3);
            };
            let mut sign_ids = context.recent_sign_ids;
            sign_ids.sort_unstable();
            sign_ids.dedup();
            let Ok(face) = chat_face.with_basis(FaceBasis {
                body_id: Some(context.body_id),
                wake_id: Some(context.wake_id),
                plan_id: None,
                active_play_id: None,
                sign_ids,
                source_document_id: None,
                checked_plot_id: None,
                expanded_plot_id: None,
            }) else {
                return fail(FailureCode::InvalidInput, 3);
            };
            if serde_json::to_writer(BoundedFaceWriter(&mut self.encoded), &face).is_err() {
                return fail(FailureCode::StorageExhausted, 1);
            }
            let length = self.encoded.len() as u32;
            if !io.output_ready_for(FACE, length) {
                return StepOutcome::Await;
            }
            let consumed = if let Some((port, _)) = input {
                io.consume(port).map(|_| ())
            } else if let Some(port) = published_close {
                io.consume_closed(port)
            } else {
                Ok(())
            };
            if consumed.is_err() || io.send_prepared(FACE, length).is_err() {
                return fail(FailureCode::WorkBudgetExhausted, 1);
            }
            let complete = staged.closed.iter().all(|closed| *closed);
            self.staged = Some(staged);
            return if complete {
                StepOutcome::Complete
            } else {
                StepOutcome::Progress
            };
        }

        for port in [HUMAN, REPLY] {
            let index = usize::from(port.0);
            if io.input_closed(port) && !self.current.closed[index] {
                if io.consume_closed(port).is_err() {
                    return fail(FailureCode::InvalidLifecycle, 1);
                }
                let mut staged = self.current.clone();
                staged.closed[index] = true;
                let complete = staged.closed.iter().all(|closed| *closed);
                self.staged = Some(staged);
                return if complete {
                    StepOutcome::Complete
                } else {
                    StepOutcome::Progress
                };
            }
        }
        StepOutcome::Await
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == FACE && self.staged.is_some() && !self.encoded.is_empty()).then_some(&self.encoded)
    }

    fn step_committed(&mut self) {
        if let Some(state) = self.staged.take() {
            self.current = state;
        }
    }

    fn cancel(&mut self) {
        self.staged = None;
        self.encoded.clear();
    }
}

impl Conversation {
    fn revise_connection(&mut self) -> Result<(), conduit_chat::ChatStateRefusal> {
        if self.repeated {
            let connection = if self.closed.iter().any(|closed| *closed)
                || self.turn >= conduit_ai::MAXIMUM_GENERATED_TURNS
            {
                ChatConnectionState::Disconnected
            } else if self.chat.body_reply_pending() {
                ChatConnectionState::Connecting
            } else {
                ChatConnectionState::Connected
            };
            self.chat.set_connection(connection)?;
        }
        Ok(())
    }

    fn admit(&mut self, port: PortId, value: &[u8]) -> Result<(), conduit_chat::ChatStateRefusal> {
        use conduit_chat::ChatStateRefusal;
        if port == HUMAN {
            if (!self.repeated && self.turn != 0) || self.closed[usize::from(REPLY.0)] {
                return Err(ChatStateRefusal::ReplyOutOfOrder);
            }
            let turn = self
                .turn
                .checked_add(1)
                .ok_or(ChatStateRefusal::SequenceExhausted)?;
            let message = conduit_tongues::decode_committed_user_message(value)
                .map_err(|_| ChatStateRefusal::MalformedMessage)?;
            self.chat
                .receive_committed_human(&message.turn_identity, message.text.as_bytes())?;
            self.turn = turn;
            self.stream = None;
            return Ok(());
        }
        if !self.chat.body_reply_pending() {
            return Err(ChatStateRefusal::ReplyOutOfOrder);
        }
        let segment = if self.repeated {
            use conduit_tongues::CommittedTurnSpeech;
            match conduit_tongues::decode_committed_turn_speech(value)
                .map_err(|_| ChatStateRefusal::MalformedMessage)?
            {
                CommittedTurnSpeech::Segment(turn, segment) if turn == self.turn => segment,
                CommittedTurnSpeech::Completed(turn) if turn == self.turn => {
                    return self.chat.finish_body_reply_stream();
                }
                _ => return Err(ChatStateRefusal::ReplyOutOfOrder),
            }
        } else {
            conduit_tongues::decode_speakable_segment(value)
                .map_err(|_| ChatStateRefusal::MalformedMessage)?
        };
        if self
            .stream
            .as_ref()
            .is_some_and(|stream| stream != &segment.stream_identity)
        {
            return Err(ChatStateRefusal::ReplyOutOfOrder);
        }
        let index =
            u16::try_from(segment.sequence).map_err(|_| ChatStateRefusal::ReplyOutOfOrder)?;
        self.chat.receive_reply_for_current_turn(
            BodyChatReplySegment::new(index, segment.text, u64::from(self.turn))
                .map_err(|_| ChatStateRefusal::MalformedMessage)?,
        )?;
        self.stream = Some(segment.stream_identity);
        Ok(())
    }
}

struct BoundedFaceWriter<'a>(&'a mut Vec<u8>);

impl std::io::Write for BoundedFaceWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAXIMUM_COMMITTED_CHAT_FACE_BYTES as usize - self.0.len() {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Reserve the two bounded history snapshots, the projected Face workspace,
/// the encoded Face and the canonical Body context used during one step.
pub(super) fn funded_backing_bytes() -> usize {
    let rows = conduit_chat::MAXIMUM_CHAT_HISTORY_ITEMS
        * (conduit_face::MAX_FACE_VALUE_BYTES as usize
            + 4 * conduit_face::MAX_FACE_ID_BYTES
            + core::mem::size_of::<BodyChatReplySegment>());
    core::mem::size_of::<CommittedChatFaceBack>()
        + 2 * rows
        + MAXIMUM_COMMITTED_CHAT_FACE_BYTES as usize
        + conduit_std_offers::RESIDENT_CHAT_WORKSPACE_BYTES
        + conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES
}

fn budget(gear: &PlannedGear) -> Result<BackBudget, String> {
    let offer = if repeats(gear) {
        conduit_std_offers::committed_chat_turns_face_offer()
    } else {
        conduit_std_offers::committed_chat_face_offer()
    };
    exact_pure_gear(gear, &offer)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
        maximum_value_bytes: MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
        host_requests: 0,
        sign_items: 32,
    })
}

fn repeats(gear: &PlannedGear) -> bool {
    gear.implementation_id.as_str() == conduit_std_offers::COMMITTED_CHAT_TURNS_FACE_IMPLEMENTATION
}

fn prepare(gear: &PlannedGear, _: &mut HostedValueStore) -> Result<InstalledBack, String> {
    budget(gear)?;
    let chat = ChatFaceState::new(ChatFaceConfiguration {
        title: "Body Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Body".into(),
        maximum_message_bytes: conduit_chat::MAXIMUM_CHAT_MESSAGE_BYTES,
        maximum_history_items: conduit_chat::MAXIMUM_CHAT_HISTORY_ITEMS,
    })
    .map_err(|why| format!("prepare Chat Face: {why:?}"))?;
    Ok(InstalledBack::CommittedChatFace(CommittedChatFaceBack {
        current: Conversation {
            chat,
            turn: 0,
            repeated: repeats(gear),
            owner: None,
            stream: None,
            closed: [false; 2],
        },
        staged: None,
        encoded: Vec::with_capacity(MAXIMUM_COMMITTED_CHAT_FACE_BYTES as usize),
    }))
}
