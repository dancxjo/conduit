//! Repeated, ordered mapping via the existing speech result Host Call.
use super::back::{BackBudget, BackFactory, InstalledBack};
use super::recognized_turn_commit_back::RecognizedTurnCommitBack;
use conduit_core::PlannedGear;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::SPEECH_RESULTS_TO_EVENTS_STD_IMPLEMENTATION,
    budget,
    prepare,
};

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = conduit_std_offers::speech_results_to_events_std_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.host_calls != offer.host_calls
        || !placement.configuration.is_empty()
    {
        return Err("planned speech result Flow differs from installed realization".into());
    }
    Ok(())
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: (conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES
            + conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES) as u32,
        host_requests: 1,
        sign_items: 32,
        maximum_value_bytes: conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    Ok(InstalledBack::RecognizedTurnCommit(
        RecognizedTurnCommitBack::new(conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32),
    ))
}
