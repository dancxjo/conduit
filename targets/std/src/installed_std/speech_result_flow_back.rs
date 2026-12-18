//! Installed result-to-event Flow and prepared result Host Call dispatch.

use super::back::{BackBudget, BackFactory, InstalledBack};
use super::speech_recognition_adapter_back::validate;
use conduit_core::PlannedGear;

pub(super) static RESULTS_FLOW_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::SPEECH_RESULTS_TO_EVENTS_STD_IMPLEMENTATION,
    budget: results_flow_budget,
    prepare: prepare_results_flow,
};

fn results_flow_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(
        placement,
        &conduit_std_offers::speech_results_to_events_std_offer(),
    )?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
        host_requests: 1,
        sign_items: 16 * conduit_tongues::MAXIMUM_CLIPS_PER_RECOGNITION_PLAY as u16,
        maximum_value_bytes: conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES
            .max(conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES)
            as u32,
    })
}

fn prepare_results_flow(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    results_flow_budget(placement)?;
    Ok(InstalledBack::RecognizedTurnCommit(
        super::recognized_turn_commit_back::RecognizedTurnCommitBack::new(
            conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
        ),
    ))
}

pub(super) struct SpeechResultToEventStreamHost {
    successive: bool,
}

impl SpeechResultToEventStreamHost {
    pub(super) fn execute(&mut self, input: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let result = if self.successive {
            conduit_tongues::recognition_result_to_flow_event(input)
        } else {
            conduit_tongues::recognition_result_to_terminal_event(input).map(Some)
        };
        result.map_err(|error| format!("adapt recognition result to event stream: {error:?}"))
    }

    pub(super) fn cancel(&mut self) {}
}

fn selects_result(placement: &conduit_core::PlannedGear) -> bool {
    matches!(
        placement.implementation_id.as_str(),
        conduit_std_offers::SPEECH_RESULT_TO_EVENT_STREAM_STD_IMPLEMENTATION
            | conduit_std_offers::SPEECH_RESULTS_TO_EVENTS_STD_IMPLEMENTATION
    )
}

pub(super) fn result_hosts_backing_bytes(
    fragment: &conduit_core::PlanFragment,
) -> Result<usize, String> {
    if !fragment.placements.iter().any(selects_result) {
        return Ok(0);
    }
    fragment
        .placements
        .len()
        .checked_mul(core::mem::size_of::<Option<SpeechResultToEventStreamHost>>())
        .ok_or_else(|| "speech result host table backing overflow".into())
}

pub(super) fn prepare_result_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Vec<Option<SpeechResultToEventStreamHost>> {
    if !fragment.placements.iter().any(selects_result) {
        return Vec::new();
    }
    fragment
        .placements
        .iter()
        .map(|placement| {
            selects_result(placement).then(|| SpeechResultToEventStreamHost {
                successive: placement.implementation_id.as_str()
                    == conduit_std_offers::SPEECH_RESULTS_TO_EVENTS_STD_IMPLEMENTATION,
            })
        })
        .collect()
}
