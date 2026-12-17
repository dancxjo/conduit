//! One bounded Body Chat history projected onto an ordinary Face Flow.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_chat::{ChatConnectionState, ChatFaceConfiguration, ChatFaceState};
use conduit_core::{ConfigurationValue, PlannedGear};
use conduit_face::MAX_FACE_TOTAL_BYTES;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, HostedValueStore, PortId,
};
use std::io::Cursor;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::CHAT_STATE_STD_IMPLEMENTATION,
    budget,
    prepare,
};

const MESSAGE: PortId = PortId(0);
const CONNECTION: PortId = PortId(1);
const FACE: PortId = PortId(0);

pub(super) struct ChatStateBack {
    history: ChatFaceState,
    remaining: u32,
    encoded: Box<[u8]>,
    length: usize,
    pending: bool,
    message_closed: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for ChatStateBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.pending {
            if !io.output_ready_for(FACE, self.length as u32) {
                return StepOutcome::Await;
            }
            if io.send_prepared(FACE, self.length as u32).is_err() {
                return fail(FailureCode::StorageExhausted, 1);
            }
            self.pending = false;
            return StepOutcome::Progress;
        }

        if io.input(MESSAGE).is_some() {
            let Some(message) = bytes.input(MESSAGE) else {
                return fail(FailureCode::InvalidInput, 2);
            };
            if self.remaining == 0 {
                return fail(FailureCode::WorkBudgetExhausted, 2);
            }
            if self.history.receive(message).is_err() {
                return fail(FailureCode::InvalidInput, 2);
            }
            io.consume(MESSAGE).expect("present Body Chat message");
            return self.stage();
        }

        if io.input(CONNECTION).is_some() {
            let connection = match bytes.input(CONNECTION) {
                Some([1]) => ChatConnectionState::Connected,
                Some([0]) => ChatConnectionState::Disconnected,
                _ => return fail(FailureCode::InvalidInput, 3),
            };
            let revision = self.history.revision();
            if self.history.set_connection(connection).is_err() {
                return fail(FailureCode::WorkBudgetExhausted, 3);
            }
            io.consume(CONNECTION)
                .expect("present Body Chat connection");
            return if revision == self.history.revision() {
                StepOutcome::Progress
            } else {
                self.stage()
            };
        }

        if self.message_closed {
            StepOutcome::Complete
        } else if io.input_closed(MESSAGE) {
            self.message_closed = true;
            io.consume_closed(MESSAGE)
                .expect("closed Body Chat message Flow");
            StepOutcome::Complete
        } else {
            StepOutcome::Await
        }
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == FACE && self.length != 0).then(|| &self.encoded[..self.length])
    }

    fn cancel(&mut self) {
        self.encoded[..self.length].fill(0);
        self.pending = false;
        self.length = 0;
    }
}

impl ChatStateBack {
    fn stage(&mut self) -> StepOutcome {
        if self.remaining == 0 {
            return fail(FailureCode::WorkBudgetExhausted, 4);
        }
        let Ok(face) = self.history.face() else {
            return fail(FailureCode::InvalidInput, 4);
        };
        let mut writer = Cursor::new(self.encoded.as_mut());
        if serde_json::to_writer(&mut writer, &face).is_err() {
            return fail(FailureCode::StorageExhausted, 4);
        }
        self.length = writer.position() as usize;
        self.remaining -= 1;
        self.pending = true;
        StepOutcome::Progress
    }
}

fn fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

fn configuration(placement: &PlannedGear) -> Result<ChatFaceConfiguration, String> {
    let offer = conduit_std_offers::chat_state_std_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.semantic_contract != offer.semantic_contract
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
        || placement.configuration.len() != 7
    {
        return Err("selected Chat Face differs from its installed contract".into());
    }
    let field = |key: &str| {
        placement
            .configuration
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| &entry.value)
            .ok_or_else(|| format!("missing Chat Face configuration {key}"))
    };
    let text = |key: &str| match field(key)? {
        ConfigurationValue::Text(value) if !value.is_empty() && value.len() <= 256 => {
            Ok(value.clone())
        }
        _ => Err(format!("invalid Chat Face text configuration {key}")),
    };
    let count = |key: &str| match field(key)? {
        ConfigurationValue::U64(value) => {
            u32::try_from(*value).map_err(|_| format!("invalid Chat Face count {key}"))
        }
        _ => Err(format!("invalid Chat Face count configuration {key}")),
    };
    let configuration = ChatFaceConfiguration {
        title: text("title")?,
        history_label: text("history-label")?,
        input_label: text("input-label")?,
        submit_label: text("submit-label")?,
        status_label: text("status-label")?,
        maximum_message_bytes: count("maximum-message-bytes")?,
        maximum_history_items: count("maximum-history-items")? as usize,
    };
    configuration
        .validate()
        .map_err(|error| format!("invalid Chat Face configuration: {error:?}"))?;
    Ok(configuration)
}

pub(super) fn backing_bytes(placement: &PlannedGear) -> Result<usize, String> {
    let settings = configuration(placement)?;
    // The retained encoding, owned Face projection and its validation scratch
    // are bounded by the same audited Face envelope.
    Ok(3 * MAX_FACE_TOTAL_BYTES
        + settings.maximum_history_items
            * (settings.maximum_message_bytes as usize + core::mem::size_of::<(u64, String)>()))
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    configuration(placement)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: MAX_FACE_TOTAL_BYTES as u32,
        host_requests: 0,
        sign_items: 16,
        maximum_value_bytes: MAX_FACE_TOTAL_BYTES as u32,
    })
}

fn prepare(placement: &PlannedGear, _: &mut HostedValueStore) -> Result<InstalledBack, String> {
    let history = ChatFaceState::new(configuration(placement)?)
        .map_err(|error| format!("prepare Body Chat history: {error:?}"))?;
    Ok(InstalledBack::ChatState(ChatStateBack {
        history,
        remaining: conduit_std_offers::CHAT_STATE_STD_MAXIMUM_UPDATES,
        encoded: vec![0; MAX_FACE_TOTAL_BYTES].into_boxed_slice(),
        length: 0,
        pending: false,
        message_closed: false,
    }))
}

pub(super) static CONNECTION_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::CHAT_CURRENT_CONNECTION_STD_IMPLEMENTATION,
    budget: connection_budget,
    prepare: prepare_connection,
};

#[derive(Default)]
pub(super) struct ChatCurrentConnectionBack {
    published: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for ChatCurrentConnectionBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let source = PortId(0);
        let output = PortId(0);
        if self.published {
            return StepOutcome::Complete;
        }
        let Some(value) = io.input(source) else {
            return StepOutcome::Await;
        };
        if !matches!(bytes.input(source), Some([0] | [1])) {
            return fail(FailureCode::InvalidInput, 1);
        }
        if !io.output_ready_for(output, 1) {
            return StepOutcome::Await;
        }
        io.consume(source).expect("present Chat connection source");
        io.send(output, value)
            .expect("ready Chat connection output");
        self.published = true;
        StepOutcome::Progress
    }
}

fn connection_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = conduit_std_offers::chat_current_connection_std_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.semantic_contract != offer.semantic_contract
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
        || !placement.configuration.is_empty()
    {
        return Err("selected Chat connection differs from its installed contract".into());
    }
    Ok(BackBudget {
        value_items: 0,
        value_bytes: 0,
        host_requests: 0,
        sign_items: 16,
        maximum_value_bytes: 1,
    })
}

fn prepare_connection(
    placement: &PlannedGear,
    _: &mut HostedValueStore,
) -> Result<InstalledBack, String> {
    connection_budget(placement)?;
    Ok(InstalledBack::ChatCurrentConnection(
        ChatCurrentConnectionBack::default(),
    ))
}

pub(super) static BOOL_LITERAL_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::BOOL_LITERAL_STD_IMPLEMENTATION,
    budget: bool_literal_budget,
    prepare: prepare_bool_literal,
};

fn bool_literal_value(placement: &PlannedGear) -> Result<conduit_core::InfoBool, String> {
    let offer = conduit_std_offers::bool_literal_std_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.semantic_contract != offer.semantic_contract
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
    {
        return Err("selected Boolean literal differs from its installed contract".into());
    }
    let [field] = placement.configuration.as_slice() else {
        return Err("Boolean literal requires its exact value configuration".into());
    };
    match (&*field.key, &field.value) {
        ("value", ConfigurationValue::Bool(value)) => Ok(conduit_core::InfoBool::new(*value)),
        _ => Err("Boolean literal requires a Boolean value".into()),
    }
}

fn bool_literal_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    bool_literal_value(placement)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: 1,
        maximum_value_bytes: 1,
        host_requests: 0,
        sign_items: 16,
    })
}

fn prepare_bool_literal(
    placement: &PlannedGear,
    values: &mut HostedValueStore,
) -> Result<InstalledBack, String> {
    use conduit_kernel::ValueStorage;
    let value = values
        .store(&bool_literal_value(placement)?.encode())
        .map_err(|error| format!("store Boolean literal: {error:?}"))?;
    Ok(InstalledBack::StructuredLiteral(
        super::structured_values_back::StructuredLiteralBack::prepared(value),
    ))
}
