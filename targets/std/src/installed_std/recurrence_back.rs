//! Finite preparation and ordinary-kernel emission for recurrence occurrences.

use super::back::{BackBudget, BackFactory, InstalledBack};
use super::recurrence_codec;
use super::recurrence_encoding;
use conduit_core::{ConfigurationValue, PlannedGear, StructuredInfoValue};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    PortId, ValueRef, ValueStorage,
};
use conduit_plot::rust_binding::NativeRustBinding;
use conduit_time::{AnnualRequest, RecurrenceRule};

pub(super) static ANNUAL_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::ANNUAL_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::RECURRENCE_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct RecurrenceBack {
    result: ValueRef,
    emitted: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for RecurrenceBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.emitted {
            return StepOutcome::Complete;
        }
        if !io.output_ready(PortId(0)) {
            return StepOutcome::Await;
        }
        io.send(PortId(0), self.result)
            .expect("ready recurrence result output");
        self.emitted = true;
        StepOutcome::Progress
    }
}

fn request(
    placement: &PlannedGear,
    expected: conduit_core::StructuredInfoType,
) -> Result<StructuredInfoValue, String> {
    let [entry] = placement.configuration.as_slice() else {
        return Err("recurrence requires one exact planned request".into());
    };
    let ("request", ConfigurationValue::Structured(configuration)) =
        (entry.key.as_str(), &entry.value)
    else {
        return Err("recurrence planned request is malformed".into());
    };
    let value = StructuredInfoValue::from_canonical_bytes(configuration.canonical_value())
        .map_err(|error| format!("decode planned recurrence request: {error:?}"))?;
    if value.value_type() != &expected
        || configuration.profile()
            != expected
                .profile()
                .map_err(|error| format!("profile recurrence request: {error:?}"))?
                .value_kind()
    {
        return Err("recurrence planned request type/profile mismatch".into());
    }
    Ok(value)
}

fn encode(placement: &PlannedGear) -> Result<Vec<u8>, String> {
    let annual = placement.kind_id.as_str() == conduit_semantic_catalog::ANNUAL_KIND;
    let offer = if annual {
        conduit_std_offers::annual_std_offer()
    } else {
        conduit_std_offers::recurrence_std_offer()
    };
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
    {
        return Err("planned recurrence differs from installed realization".into());
    }
    if annual {
        let ty =
            AnnualRequest::semantic_type().map_err(|e| format!("annual request type: {e:?}"))?;
        let annual = AnnualRequest::from_structured(request(placement, ty)?)
            .map_err(|e| format!("annual request: {e:?}"))?;
        let result = annual
            .resolve()
            .map_err(|e| format!("annual resolution refused: {e:?}"))?;
        return result
            .into_structured()
            .map_err(|e| format!("annual batch: {e:?}"))?
            .canonical_bytes()
            .map_err(|e| format!("annual encoding: {e:?}"));
    }
    let request = recurrence_codec::decode(&request(
        placement,
        conduit_semantic_catalog::recurrence_request_type(),
    )?)?;
    if request.expansion.maximum_results
        > u32::from(conduit_semantic_catalog::RECURRENCE_MAXIMUM_RESULTS)
    {
        return Err("recurrence result bound exceeds the installed profile".into());
    }
    recurrence_encoding::encode_batch(&expand(&request)?)
}

fn expand(
    request: &recurrence_codec::DecodedRecurrence,
) -> Result<Vec<conduit_time::RecurrenceOccurrence>, String> {
    let result = match request.definition.rule {
        RecurrenceRule::CivilWeekdays { .. } => request.definition.expand_civil(
            &request.expansion,
            &request.resolutions,
            request.policy,
        ),
        _ if request.resolutions.is_empty() => request.definition.expand(&request.expansion),
        _ => return Err("non-civil recurrence cannot carry civil resolution truth".into()),
    };
    result.map_err(|error| format!("recurrence expansion refusal: {error:?}"))
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let encoded = encode(placement)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: encoded
            .len()
            .try_into()
            .map_err(|_| "recurrence byte budget overflow")?,
        host_requests: 0,
        sign_items: 32,
        maximum_value_bytes: encoded
            .len()
            .try_into()
            .map_err(|_| "recurrence value bound overflow")?,
    })
}

fn prepare(
    placement: &PlannedGear,
    values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let encoded = encode(placement)?;
    let result = values
        .store(&encoded)
        .map_err(|error| format!("store recurrence result: {error:?}"))?;
    Ok(InstalledBack::Recurrence(RecurrenceBack {
        result,
        emitted: false,
    }))
}
