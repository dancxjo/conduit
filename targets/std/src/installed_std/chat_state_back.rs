use conduit_chat::{
    ChatConnectionState, ChatFaceConfiguration, ChatFaceState, ChatStateRefusal, PreparedChatFace,
};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, HostCallOutcome,
    PortId, RequestId,
};
use std::io::{self, Cursor, Write};

pub const MESSAGE: PortId = PortId(0);
pub const LIVE: PortId = PortId(1);
pub const FACE: PortId = PortId(0);
pub const CONNECTION_CALL: HostCallId = HostCallId(0);
pub const MESSAGE_CALL: HostCallId = HostCallId(1);

pub struct ChatStateBack {
    pending: Option<RequestId>,
    next: u32,
    message_bytes: u32,
}

impl ChatStateBack {
    pub fn new(message_bytes: u32) -> Self {
        Self {
            pending: None,
            next: 0,
            message_bytes,
        }
    }
}

impl<const PORTS: usize> StepBack<PORTS> for ChatStateBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some(pending) = self.pending {
            let Some((request, outcome)) = io.host_completion() else {
                return StepOutcome::Await;
            };
            if request != pending {
                return fail(FailureCode::InvalidLifecycle);
            }
            let output = match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => output,
                (HostCallDisposition::Denied, _, _) => return fail(FailureCode::HostCallDenied),
                (HostCallDisposition::Cancelled, _, _) => return fail(FailureCode::Cancelled),
                (HostCallDisposition::Failed, _, Some(failure)) => {
                    return StepOutcome::Fail(failure)
                }
                _ => return fail(FailureCode::HostCallFailed),
            };
            if !io.output_ready_for(FACE, output.value.byte_len) {
                return StepOutcome::Await;
            }
            io.consume_host_completion()
                .expect("observed Chat Face completion");
            io.send(FACE, output.value)
                .expect("observed exact Chat Face credit");
            self.pending = None;
            return StepOutcome::Progress;
        }
        for (port, call, maximum) in [
            (MESSAGE, MESSAGE_CALL, self.message_bytes),
            (LIVE, CONNECTION_CALL, 1),
        ] {
            let Some(value) = io.input(port) else {
                continue;
            };
            let Ok(input) = BoundedValueRef::new(value, maximum) else {
                return fail(FailureCode::InvalidInput);
            };
            let Some(next) = self.next.checked_add(1) else {
                return fail(FailureCode::IdentityCapacityExhausted);
            };
            let request = RequestId(self.next);
            io.consume(port).expect("observed Chat input");
            io.request_host_call(request, call, input)
                .expect("planned Chat Host Call");
            self.next = next;
            self.pending = Some(request);
            return StepOutcome::Progress;
        }
        if io.input_closed(MESSAGE) {
            io.consume_closed(MESSAGE)
                .expect("observed Chat message Flow close");
            return StepOutcome::Complete;
        }
        StepOutcome::Await
    }

    fn cancel(&mut self) {
        self.pending = None;
    }
}

fn fail(code: FailureCode) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail: 0 })
}

#[derive(Debug, PartialEq, Eq)]
pub enum ChatHostRefusal {
    State(ChatStateRefusal),
    InvalidOperation,
    InvalidConnection,
    Output,
    Extent,
}

impl ChatHostRefusal {
    pub(super) fn outcome(self) -> HostCallOutcome {
        use ChatStateRefusal as State;
        let (disposition, code) = match self {
            Self::InvalidConnection
            | Self::State(State::EmptyMessage | State::OversizeMessage | State::MalformedMessage) => {
                (HostCallDisposition::Denied, FailureCode::HostCallDenied)
            }
            Self::State(State::SequenceExhausted) => (
                HostCallDisposition::Failed,
                FailureCode::IdentityCapacityExhausted,
            ),
            Self::Output | Self::Extent => {
                (HostCallDisposition::Failed, FailureCode::StorageExhausted)
            }
            Self::InvalidOperation
            | Self::State(State::InvalidConfiguration | State::InvalidFace) => {
                (HostCallDisposition::Failed, FailureCode::InvalidLifecycle)
            }
        };
        HostCallOutcome {
            disposition,
            output: None,
            failure: Some(Failure { code, detail: 0 }),
        }
    }
}

impl From<ChatStateRefusal> for ChatHostRefusal {
    fn from(value: ChatStateRefusal) -> Self {
        Self::State(value)
    }
}

pub struct ChatStateHost {
    state: ChatFaceState,
    projection: PreparedChatFace,
    bytes: Box<[u8]>,
}

#[derive(Default)]
struct WireCount(usize);

impl Write for WireCount {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .ok_or(io::ErrorKind::InvalidData)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn wire_extent(configuration: &ChatFaceConfiguration) -> Result<usize, ChatHostRefusal> {
    let specimen = conduit_chat::maximum_wire_specimen(configuration.clone())?;
    let mut count = WireCount::default();
    serde_json::to_writer(&mut count, &specimen).map_err(|_| ChatHostRefusal::Extent)?;
    if count.0 > conduit_face::MAX_FACE_TOTAL_BYTES {
        return Err(ChatHostRefusal::Extent);
    }
    Ok(count.0)
}

impl ChatStateHost {
    pub fn new(configuration: ChatFaceConfiguration) -> Result<Self, ChatHostRefusal> {
        let wire_bytes = wire_extent(&configuration)?;
        Ok(Self {
            state: ChatFaceState::new(configuration.clone())?,
            projection: PreparedChatFace::new(configuration)?,
            bytes: vec![0; wire_bytes].into_boxed_slice(),
        })
    }

    pub fn execute(
        &mut self,
        operation: HostCallId,
        input: &[u8],
    ) -> Result<&[u8], ChatHostRefusal> {
        match operation {
            CONNECTION_CALL => {
                let connection = match input {
                    [0] => ChatConnectionState::Disconnected,
                    [1] => ChatConnectionState::Connected,
                    _ => return Err(ChatHostRefusal::InvalidConnection),
                };
                self.state.set_connection(connection)?;
            }
            MESSAGE_CALL => self.state.receive(input)?,
            _ => return Err(ChatHostRefusal::InvalidOperation),
        }
        let face = self.projection.project(&self.state)?;
        let mut output = Cursor::new(self.bytes.as_mut());
        serde_json::to_writer(&mut output, face).map_err(|_| ChatHostRefusal::Output)?;
        let length = output.position() as usize;
        Ok(&self.bytes[..length])
    }
}

use super::back::{BackBudget, BackFactory, InstalledBack};
pub(super) mod funding;

pub(super) const IMPLEMENTATION: &str = "std/chat-state@1";
const PROFILE: &str = "std/chat-state-kernel@1";
const ARTIFACT: &str = "conduit-std-host/chat-state@1";

pub(super) fn offer() -> conduit_core::CapabilityOffer {
    let mut offer = conduit_chat::chat_state_offer();
    offer.capability_id = "std/chat-state".into();
    offer.implementation.implementation_id = IMPLEMENTATION.into();
    offer.implementation.execution_profile_id = PROFILE.into();
    offer.implementation.artifact_id = ARTIFACT.into();
    offer
}

fn configuration(placement: &conduit_core::PlannedGear) -> Result<ChatFaceConfiguration, String> {
    let expected = offer();
    if placement.semantic_contract != expected.semantic_contract
        || placement.kind_id != expected.kind_id
        || placement.kind_contract_revision != expected.kind_contract_revision
        || placement.execution_profile_id != expected.implementation.execution_profile_id
        || placement.implementation_id != expected.implementation.implementation_id
        || placement.artifact_id != expected.implementation.artifact_id
        || placement.inputs != expected.inputs
        || placement.outputs != expected.outputs
        || placement.host_calls != expected.host_calls
        || placement.limits != expected.limits
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
    {
        return Err("planned Chat state differs from the selected Back".into());
    }
    ChatFaceConfiguration::from_plan_configuration(&placement.configuration)
        .map_err(|refusal| format!("Chat state configuration: {refusal:?}"))
}

fn budget(placement: &conduit_core::PlannedGear) -> Result<BackBudget, String> {
    let configuration = configuration(placement)?;
    let output = wire_extent(&configuration)
        .map_err(|error| format!("Chat state Face wire extent: {error:?}"))?
        as u32;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: output + configuration.maximum_message_bytes,
        host_requests: 2,
        sign_items: 32,
        maximum_value_bytes: output,
    })
}

fn prepare(
    placement: &conduit_core::PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let configuration = configuration(placement)?;
    Ok(InstalledBack::ChatState(ChatStateBack::new(
        configuration.maximum_message_bytes,
    )))
}

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) fn prepare_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Result<Vec<Option<ChatStateHost>>, String> {
    let selected = |placement: &conduit_core::PlannedGear| {
        placement.implementation_id.as_str() == IMPLEMENTATION
    };
    if !fragment.placements.iter().any(selected) {
        return Ok(Vec::new());
    }
    fragment
        .placements
        .iter()
        .map(|placement| {
            if !selected(placement) {
                return Ok(None);
            }
            ChatStateHost::new(configuration(placement)?)
                .map(Some)
                .map_err(|error| format!("prepare Chat state host: {error:?}"))
        })
        .collect()
}

pub(super) fn accepts_contract(contract: &str) -> bool {
    matches!(
        contract,
        conduit_chat::CHAT_STATE_CONNECTION_HOST_CALL | conduit_chat::CHAT_STATE_MESSAGE_HOST_CALL
    )
}

impl ChatStateHost {
    pub(super) fn execute_contract(
        &mut self,
        contract: &str,
        input: &[u8],
    ) -> Result<&[u8], ChatHostRefusal> {
        let operation = match contract {
            conduit_chat::CHAT_STATE_CONNECTION_HOST_CALL => CONNECTION_CALL,
            conduit_chat::CHAT_STATE_MESSAGE_HOST_CALL => MESSAGE_CALL,
            _ => return Err(ChatHostRefusal::InvalidOperation),
        };
        self.execute(operation, input)
    }
}

#[cfg(test)]
mod tests;
