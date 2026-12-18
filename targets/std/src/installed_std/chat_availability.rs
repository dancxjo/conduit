use conduit_core::{CapabilityOffer, InfoBool, BOOL_ENCODED_LEN};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    CanonicalValue, Failure, FailureCode, PortId,
};

pub(super) const LITERAL: &str = "std/boolean-literal@1";
pub(super) const ADAPTER: &str = "std/chat-current-connection@1";
const PORT: PortId = PortId(0);

pub fn literal_offer() -> CapabilityOffer {
    conduit_semantic_catalog::realization_offer(
        conduit_semantic_catalog::bool_literal_contract(),
        conduit_semantic_catalog::VALUE_PRIMITIVE_CONTRACT_REVISION,
        conduit_semantic_catalog::RealizationOfferIdentity {
            capability: LITERAL,
            execution_profile: LITERAL,
            implementation: LITERAL,
            artifact: "conduit-std-host/boolean-literal@1",
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
}

pub fn connection_offer() -> CapabilityOffer {
    let mut offer = conduit_chat::browser_chat_family()
        .capabilities
        .into_iter()
        .find(|offer| offer.kind_id.as_str() == conduit_chat::CHAT_CURRENT_CONNECTION_KIND)
        .expect("catalogued current connection contract");
    offer.capability_id = ADAPTER.into();
    offer.implementation.implementation_id = ADAPTER.into();
    offer.implementation.execution_profile_id = ADAPTER.into();
    offer.implementation.artifact_id = "conduit-std-host/chat-current-connection@1".into();
    offer.host_calls.clear();
    offer
}

pub struct BoolLiteral {
    value: InfoBool,
    emitted: bool,
}

impl BoolLiteral {
    pub fn new(value: bool) -> Self {
        Self {
            value: InfoBool::new(value),
            emitted: false,
        }
    }
}

impl<const PORTS: usize> StepBack<PORTS> for BoolLiteral {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.emitted {
            return StepOutcome::Complete;
        }
        if !io.output_ready_for(PORT, BOOL_ENCODED_LEN as u32) {
            return StepOutcome::Await;
        }
        let value = CanonicalValue::new(&self.value.encode()).expect("one exact Boolean byte");
        io.send_canonical(PORT, value)
            .expect("bounded literal output");
        self.emitted = true;
        StepOutcome::Progress
    }
}

#[derive(Default)]
pub struct CurrentConnection {
    emitted: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for CurrentConnection {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.emitted {
            return StepOutcome::Complete;
        }
        let Some(value) = io.input(PORT) else {
            return StepOutcome::Await;
        };
        let Some(boolean) = bytes
            .input(PORT)
            .and_then(|input| InfoBool::decode(input).ok())
        else {
            return StepOutcome::Fail(Failure {
                code: FailureCode::InvalidInput,
                detail: 0,
            });
        };
        if !io.output_ready_for(PORT, value.byte_len) {
            return StepOutcome::Await;
        }
        io.consume(PORT).expect("observed connection input");
        let canonical = CanonicalValue::new(&boolean.encode()).expect("one exact Boolean byte");
        io.send_canonical(PORT, canonical)
            .expect("bounded current Boolean output");
        self.emitted = true;
        StepOutcome::Progress
    }
}

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{ConfigurationValue, PlannedGear};

pub(super) static BOOL_LITERAL_FACTORY: BackFactory = BackFactory {
    implementation_id: LITERAL,
    budget,
    prepare,
};

pub(super) static CURRENT_CONNECTION_FACTORY: BackFactory = BackFactory {
    implementation_id: ADAPTER,
    budget,
    prepare,
};

fn selection(placement: &PlannedGear) -> Result<InstalledBack, String> {
    let (expected, selected) = match placement.implementation_id.as_str() {
        LITERAL => {
            let [value] = placement.configuration.as_slice() else {
                return Err("selected Boolean literal requires one configured value".into());
            };
            let ConfigurationValue::Bool(configured) = value.value else {
                return Err("selected Boolean literal has a non-Boolean value".into());
            };
            if value.key.as_str() != "value" {
                return Err("selected Boolean literal has an unknown setting".into());
            }
            (
                literal_offer(),
                InstalledBack::ChatBoolLiteral(BoolLiteral::new(configured)),
            )
        }
        ADAPTER if placement.configuration.is_empty() => (
            connection_offer(),
            InstalledBack::ChatCurrentConnection(CurrentConnection::default()),
        ),
        _ => return Err("unknown or misconfigured Chat availability Back".into()),
    };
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
        return Err("Chat availability placement differs from the exact selected Back".into());
    }
    Ok(selected)
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    selection(placement)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: BOOL_ENCODED_LEN as u32,
        host_requests: 0,
        sign_items: 16,
        maximum_value_bytes: BOOL_ENCODED_LEN as u32,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    selection(placement)
}
