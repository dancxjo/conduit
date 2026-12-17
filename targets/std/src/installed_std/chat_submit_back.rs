//! Project a committed interaction into the Body Chat text Flow.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_chat::{
    CHAT_MESSAGE_INPUT, CHAT_MESSAGE_TARGET, CHAT_SEND_ACTION, MAXIMUM_CHAT_MESSAGE_BYTES,
};
use conduit_core::{ConfigurationValue, PlannedGear};
use conduit_face::{FaceInteraction, MAX_FACE_INTERACTION_BYTES, UTF8_TEXT_VALUE_KIND};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, HostedValueStore, PortId,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::CHAT_SUBMIT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct ChatSubmitBack {
    maximum_message_bytes: usize,
    remaining: u32,
    output: [u8; MAXIMUM_CHAT_MESSAGE_BYTES as usize],
    length: usize,
}

impl<const PORTS: usize> StepBack<PORTS> for ChatSubmitBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let port = PortId(0);
        if io.input(port).is_some() {
            if self.remaining == 0 {
                return fail(FailureCode::WorkBudgetExhausted);
            }
            let Some(input) = bytes.input(port) else {
                return fail(FailureCode::InvalidInput);
            };
            let Ok(text) = FaceInteraction::checked_single_argument(
                input,
                CHAT_SEND_ACTION,
                CHAT_MESSAGE_TARGET,
                CHAT_MESSAGE_INPUT,
                UTF8_TEXT_VALUE_KIND,
            ) else {
                return fail(FailureCode::InvalidInput);
            };
            if text.is_empty()
                || text.len() > self.maximum_message_bytes
                || std::str::from_utf8(text).is_err()
            {
                return fail(FailureCode::InvalidInput);
            }
            if !io.output_ready_for(port, text.len() as u32) {
                return StepOutcome::Await;
            }
            self.output[..text.len()].copy_from_slice(text);
            self.length = text.len();
            io.consume(port)
                .expect("present committed chat interaction");
            if io.send_prepared(port, self.length as u32).is_err() {
                return fail(FailureCode::StorageExhausted);
            }
            self.remaining -= 1;
            StepOutcome::Progress
        } else if io.input_closed(port) {
            io.consume_closed(port)
                .expect("observed chat input closure");
            StepOutcome::Complete
        } else {
            StepOutcome::Await
        }
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == PortId(0) && self.length != 0).then(|| &self.output[..self.length])
    }

    fn step_committed(&mut self) {
        self.output[..self.length].fill(0);
        self.length = 0;
    }

    fn cancel(&mut self) {
        self.output[..self.length].fill(0);
        self.length = 0;
    }
}

fn fail(code: FailureCode) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail: 1 })
}

fn configured(placement: &PlannedGear) -> Result<usize, String> {
    let offer = conduit_std_offers::chat_submit_std_offer();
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
        || placement.configuration.len() != 2
        || !placement.configuration.iter().any(|entry| {
            entry.key == "action" &&
                matches!(&entry.value, ConfigurationValue::Text(value) if value == CHAT_SEND_ACTION)
        })
    {
        return Err("selected Body Chat submit differs from its installed contract".into());
    }
    placement
        .configuration
        .iter()
        .find_map(|entry| match (&*entry.key, &entry.value) {
            ("maximum-message-bytes", ConfigurationValue::U64(value))
                if (1..=u64::from(MAXIMUM_CHAT_MESSAGE_BYTES)).contains(value) =>
            {
                Some(*value as usize)
            }
            _ => None,
        })
        .ok_or_else(|| "missing bounded Body Chat message extent".into())
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let maximum = configured(placement)? as u32;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: maximum,
        host_requests: 0,
        sign_items: 16,
        maximum_value_bytes: MAX_FACE_INTERACTION_BYTES as u32,
    })
}

fn prepare(placement: &PlannedGear, _: &mut HostedValueStore) -> Result<InstalledBack, String> {
    Ok(InstalledBack::ChatSubmit(ChatSubmitBack {
        maximum_message_bytes: configured(placement)?,
        remaining: conduit_std_offers::CHAT_SUBMIT_STD_MAXIMUM_TURNS,
        output: [0; MAXIMUM_CHAT_MESSAGE_BYTES as usize],
        length: 0,
    }))
}
