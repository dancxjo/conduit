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
mod tests {
    use super::*;
    use crate::{ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter};
    use conduit_core::{port_id, BaseImplementationId, ConnectionTrack, PortDirection};
    use conduit_planner::{
        default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
        ForeBoundaryKey, PlanningOptions,
    };
    use conduit_plot::{
        check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    };
    use std::collections::BTreeMap;

    #[test]
    fn chat_input_refusal_is_distinct_from_admitted_storage_failure() {
        let malformed = ChatHostRefusal::State(ChatStateRefusal::MalformedMessage).outcome();
        let storage = ChatHostRefusal::Output.outcome();
        assert_eq!(malformed.disposition, HostCallDisposition::Denied);
        assert_eq!(storage.disposition, HostCallDisposition::Failed);
        assert_eq!(storage.failure.unwrap().code, FailureCode::StorageExhausted);
    }

    #[test]
    fn selected_chat_state_publishes_canonical_faces_through_ordinary_fores() {
        let mut startup = conduit_plot::StartupCatalog::new();
        let mut profile = conduit_plot::ProfileCatalog::new();
        conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
        conduit_chat::install_browser_chat_catalogs(&mut startup, &mut profile).unwrap();
        conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile)
            .unwrap();
        let source = r#"plot steady-chat (
            >> line: Text...| <= 256B
            face: Face...| >>
        ) {
            available: boolean/literal(value = true)
            current: chat/current-connection
            chat: chat/state
            available.value >> current.source
            current.value >> chat.live
            line >> chat.message
            chat.face >> face
        }."#;
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let authored =
            expand_canonical_plot_for_authoring(&checked, "steady-chat", &profile).unwrap();
        let mut host = crate::StdHost::new();
        host.install_test_capability(offer());
        host.install_test_capability(crate::installed_std::chat_availability::literal_offer());
        host.install_test_capability(crate::installed_std::chat_availability::connection_offer());
        let hosts = [host.advertisement().clone()];
        let placements = default_expanded_placements(&authored.expanded, &hosts).unwrap();
        let bounds = [
            ("line", PortDirection::Input, 256),
            (
                "face",
                PortDirection::Output,
                conduit_face::MAX_FACE_TOTAL_BYTES as u32,
            ),
        ]
        .into_iter()
        .map(|(name, direction, byte_capacity)| {
            (
                ForeBoundaryKey {
                    direction,
                    front_port_id: port_id(name),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity,
                },
            )
        })
        .collect();
        let plan = plan_expanded_authoring_with_options(
            &authored,
            &hosts,
            &placements,
            &[BaseImplementationId::from("conduit.base/local@1")],
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: 1,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &bounds,
        )
        .unwrap();
        let fragment = &plan.fragments[0];
        let placement = fragment
            .placements
            .iter()
            .find(|gear| gear.implementation_id.as_str() == IMPLEMENTATION)
            .unwrap();
        let (budget, peak_bytes) = funding::budget(placement).unwrap();
        let hosts =
            funding::prepare_body_hosts(&[fragment], fragment.placements.len(), true).unwrap();
        let host = hosts.iter().flatten().next().unwrap();
        assert!(host.retained_heap_bytes().unwrap() <= peak_bytes);
        assert!(host.bytes.len() <= budget.maximum_value_bytes as usize);
        let inputs = [
            b"What are you doing?".as_slice(),
            b"I am talking with you.".as_slice(),
        ]
        .map(|bytes| ExternalForeInput {
            front_port_id: port_id("line"),
            track: ConnectionTrack::Payload,
            bytes: bytes.to_vec(),
        });
        #[derive(Default)]
        struct Collector(Vec<conduit_face::Face>);
        impl ExternalForeOutputAdapter for Collector {
            fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
                let face: conduit_face::Face = serde_json::from_slice(&output.bytes).unwrap();
                face.validate().unwrap();
                self.0.push(face);
                Ok(())
            }
        }
        let mut faces = Collector::default();
        let report = host
            .run_external_plot_sequence_to(
                plan.fragments[0].clone(),
                &inputs,
                &mut faces,
                &mut Vec::new(),
                &mut crate::ThreadTimer,
            )
            .unwrap();
        assert_eq!(faces.0.len(), 3);
        assert!(faces
            .0
            .last()
            .unwrap()
            .text
            .iter()
            .any(|item| item.text == "I am talking with you."));
        assert!(faces
            .0
            .last()
            .unwrap()
            .text
            .iter()
            .any(|item| item.text == "Connected"));
        assert!(matches!(
            report.observations.last().map(|item| &item.kind),
            Some(conduit_core::ObservationKind::PlanTerminal {
                disposition: conduit_core::TerminalDisposition::Completed
            })
        ));
    }
}
