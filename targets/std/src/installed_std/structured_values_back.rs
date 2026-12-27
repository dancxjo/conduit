//! Installed exact structured literal and face operations.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{
    kind_id, ConfigurationValue, PlannedGear, PortDirection, PortTemporal, StructuredInfoValue,
    MAXIMUM_STRUCTURED_CANONICAL_BYTES,
};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, HostCallDisposition, HostCallId, PortId, RequestId, ValueRef, ValueStorage,
};

pub(super) static LITERAL_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::STRUCTURED_LITERAL_STD_IMPLEMENTATION,
    budget: literal_budget,
    prepare: prepare_literal,
};
pub(super) static FACE_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::STRUCTURED_FACE_STD_IMPLEMENTATION,
    budget: face_budget,
    prepare: prepare_face,
};

pub(super) struct StructuredLiteralBack {
    value: Option<ValueRef>,
}

impl<const PORTS: usize> StepBack<PORTS> for StructuredLiteralBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let Some(value) = self.value else {
            return StepOutcome::Complete;
        };
        if !io.output_ready(PortId(0)) {
            return StepOutcome::Await;
        }
        io.send(PortId(0), value)
            .expect("ready structured literal output");
        self.value = None;
        StepOutcome::Progress
    }

    fn cancel(&mut self) {
        self.value = None;
    }
}

impl StructuredLiteralBack {
    pub(super) fn prepared(value: ValueRef) -> Self {
        Self { value: Some(value) }
    }
}

pub(super) struct StructuredFaceBack {
    pending: Option<RequestId>,
    next: u32,
}

impl<const PORTS: usize> StepBack<PORTS> for StructuredFaceBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return StepOutcome::Fail(step_failure(156));
            }
            io.consume_host_completion()
                .expect("observed structured Face completion");
            self.pending = None;
            if let Some(failure) = outcome.failure {
                return StepOutcome::Fail(failure);
            }
            if outcome.disposition != HostCallDisposition::Completed || outcome.output.is_some() {
                return StepOutcome::Fail(step_failure(156));
            }
            return StepOutcome::Complete;
        }
        if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() {
                return StepOutcome::Fail(step_failure(156));
            }
            let Ok(input) = BoundedValueRef::new(value, MAXIMUM_STRUCTURED_CANONICAL_BYTES as u32)
            else {
                return StepOutcome::Fail(step_failure(155));
            };
            let request = RequestId(self.next);
            let Some(next) = self.next.checked_add(1) else {
                return StepOutcome::Fail(step_failure(154));
            };
            io.consume(PortId(0))
                .expect("present structured Face input");
            io.request_host_call(request, HostCallId(0), input)
                .expect("single structured Face Host Call");
            self.next = next;
            self.pending = Some(request);
            return StepOutcome::Progress;
        }
        StepOutcome::Await
    }

    fn cancel(&mut self) {
        self.pending = None;
    }
}

fn step_failure(detail: u16) -> conduit_kernel::Failure {
    conduit_kernel::Failure {
        code: conduit_kernel::FailureCode::InvalidLifecycle,
        detail,
    }
}

impl StructuredFaceBack {
    pub(super) fn prepared(placement: &PlannedGear) -> Result<Self, String> {
        validate_face(placement)?;
        Ok(Self {
            pending: None,
            next: 0,
        })
    }
}

fn configured(placement: &PlannedGear) -> Result<std::borrow::Cow<'_, [u8]>, String> {
    let [entry] = placement.configuration.as_slice() else {
        return Err("structured literal requires one exact value".into());
    };
    if placement.kind_id.as_str() == conduit_semantic_catalog::SCALAR_LITERAL_KIND {
        let ("value", ConfigurationValue::I64(value)) = (entry.key.as_str(), &entry.value) else {
            return Err("Scalar literal requires one exact I64 value".into());
        };
        return Ok(conduit_core::Scalar::from_raw_microunits(*value)
            .encode()
            .to_vec()
            .into());
    }
    let ("value", ConfigurationValue::Structured(value)) = (entry.key.as_str(), &entry.value)
    else {
        return Err("structured literal value is not structured Info".into());
    };
    let output = placement
        .outputs
        .first()
        .ok_or_else(|| "structured literal output is missing".to_string())?;
    if value.profile() != &output.value_kind
        || StructuredInfoValue::from_canonical_bytes(value.canonical_value()).is_err()
    {
        return Err("structured literal profile and value disagree".into());
    }
    Ok(value.canonical_value().into())
}

fn validate_literal(placement: &PlannedGear) -> Result<(), String> {
    let [output] = placement.outputs.as_slice() else {
        return Err("structured literal requires one output".into());
    };
    let exact_front = if placement.kind_id.as_str() == conduit_semantic_catalog::SCALAR_LITERAL_KIND
    {
        let contract = conduit_semantic_catalog::scalar_literal_contract()
            .into_semantic_contract(conduit_semantic_catalog::VALUE_PRIMITIVE_CONTRACT_REVISION);
        placement.kind_contract_revision == contract.kind_contract_revision
            && placement.inputs == contract.inputs
            && placement.outputs == contract.outputs
    } else {
        placement.kind_id == kind_id(conduit_semantic_catalog::STRUCTURED_LITERAL_KIND)
            && placement.kind_contract_revision.as_str()
                == conduit_semantic_catalog::STRUCTURED_LITERAL_REVISION
    };
    if !exact_front
        || placement.execution_profile_id.as_str()
            != conduit_std_offers::STRUCTURED_LITERAL_STD_PROFILE
        || placement.implementation_id.as_str()
            != conduit_std_offers::STRUCTURED_LITERAL_STD_IMPLEMENTATION
        || placement.artifact_id.as_str() != conduit_std_offers::STRUCTURED_LITERAL_STD_ARTIFACT
        || !placement.inputs.is_empty()
        || output.port_id.as_str() != "value"
        || output.direction != PortDirection::Output
        || output.temporal != PortTemporal::Value
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
    {
        return Err("planned structured literal differs from its installation".into());
    }
    configured(placement)?;
    Ok(())
}

fn validate_face(placement: &PlannedGear) -> Result<(), String> {
    conduit_semantic_catalog::face_data_label(&placement.configuration)?;
    let [input] = placement.inputs.as_slice() else {
        return Err("structured face requires one input".into());
    };
    let numerical = placement.kind_id == kind_id(conduit_semantic_catalog::NUMERICAL_FACE_KIND);
    let exact_front = if numerical {
        conduit_semantic_catalog::numerical_face_demand_configuration(
            &placement.configuration,
            &mut conduit_core::ExactNumericWork::new(conduit_core::NUMERICAL_DEMAND_MAX_WORK),
        )?;
        let contract = conduit_semantic_catalog::numerical_face_semantic_contract();
        placement.kind_contract_revision == contract.kind_contract_revision
            && placement.inputs == contract.inputs
            && placement.outputs == contract.outputs
            && placement.semantic_contract == contract.semantic_contract()
    } else if placement.kind_id == kind_id(conduit_semantic_catalog::QUANTITY_FACE_KIND) {
        let contract = conduit_semantic_catalog::quantity_face_semantic_contract();
        placement.kind_contract_revision == contract.kind_contract_revision
            && placement.inputs == contract.inputs
            && placement.outputs == contract.outputs
    } else {
        placement.kind_id == kind_id(conduit_semantic_catalog::STRUCTURED_FACE_KIND)
            && placement.kind_contract_revision.as_str()
                == conduit_semantic_catalog::STRUCTURED_FACE_REVISION
    };
    if !exact_front
        || placement.execution_profile_id.as_str()
            != conduit_std_offers::STRUCTURED_FACE_STD_PROFILE
        || placement.implementation_id.as_str()
            != conduit_std_offers::STRUCTURED_FACE_STD_IMPLEMENTATION
        || placement.artifact_id.as_str() != conduit_std_offers::STRUCTURED_FACE_STD_ARTIFACT
        || input.port_id.as_str() != "input"
        || input.direction != PortDirection::Input
        || input.temporal != PortTemporal::Value
        || !placement.outputs.is_empty()
        || placement.host_calls.len() != 1
        || placement.host_calls[0].target_kind.as_ref()
            != Some(&kind_id(conduit_semantic_catalog::STRUCTURED_FACE_TARGET))
        || placement.resources.len() != 1
        || placement.configuration.len() != if numerical { 2 } else { 1 }
    {
        return Err("planned structured face differs from its installation".into());
    }
    Ok(())
}

fn literal_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate_literal(placement)?;
    let maximum = configured(placement)?.len() as u32;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: maximum.saturating_mul(2),
        host_requests: 0,
        sign_items: 8,
        maximum_value_bytes: maximum,
    })
}

pub(super) fn face_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate_face(placement)?;
    Ok(BackBudget {
        value_items: 0,
        value_bytes: 0,
        host_requests: 1,
        sign_items: 16,
        maximum_value_bytes: MAXIMUM_STRUCTURED_CANONICAL_BYTES as u32,
    })
}

fn prepare_literal(
    placement: &PlannedGear,
    values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate_literal(placement)?;
    let value = values
        .store(&configured(placement)?)
        .map_err(|error| format!("store structured literal: {error:?}"))?;
    Ok(InstalledBack::StructuredLiteral(StructuredLiteralBack {
        value: Some(value),
    }))
}

fn prepare_face(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    Ok(InstalledBack::StructuredFace(StructuredFaceBack::prepared(
        placement,
    )?))
}
