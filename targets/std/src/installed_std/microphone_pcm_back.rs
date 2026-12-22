//! Pull one bounded PCM block at a time through the selected capture Host Call.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{ConfigurationValue, PlannedGear};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    ValueRef, ValueStorage,
};
use conduit_std_offers::{MICROPHONE_PCM_BLOCK_BYTES, MICROPHONE_PCM_BLOCK_MILLIS};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::MICROPHONE_PCM_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct MicrophonePcmBack {
    continuation: ValueRef,
    pending: Option<RequestId>,
    complete: bool,
    schedule: CaptureSchedule,
}

impl<const PORTS: usize> StepBack<PORTS> for MicrophonePcmBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.complete {
            return StepOutcome::Complete;
        }
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return fail(FailureCode::InvalidLifecycle);
            }
            return match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    if self.schedule.ends_window(request) {
                        return fail(FailureCode::WorkBudgetExhausted);
                    }
                    if output.admitted_bytes != MICROPHONE_PCM_BLOCK_BYTES {
                        return fail(FailureCode::HostCallFailed);
                    }
                    if !io.output_ready_for(PortId(0), output.value.byte_len) {
                        return StepOutcome::Await;
                    }
                    let continuation = BoundedValueRef::new(self.continuation, 1)
                        .expect("prepared capture marker");
                    let Some(next) = request.0.checked_add(1).map(RequestId) else {
                        return fail(FailureCode::IdentityCapacityExhausted);
                    };
                    io.consume_host_completion()
                        .expect("observed capture completion");
                    io.send(PortId(0), output.value).expect("ready PCM output");
                    io.request_host_call(next, HostCallId(0), continuation)
                        .expect("admitted capture continuation");
                    self.pending = Some(next);
                    StepOutcome::Progress
                }
                (HostCallDisposition::Completed, None, None)
                    if self.schedule.ends_window(request) =>
                {
                    if let Some(next) = self.schedule.next_window(request) {
                        let continuation = BoundedValueRef::new(self.continuation, 1)
                            .expect("prepared capture marker");
                        io.consume_host_completion()
                            .expect("observed capture closure");
                        io.request_host_call(next, HostCallId(0), continuation)
                            .expect("admitted next capture window");
                        self.pending = Some(next);
                        return StepOutcome::Progress;
                    }
                    io.consume_host_completion()
                        .expect("observed capture closure");
                    io.discard(self.continuation)
                        .expect("release capture marker");
                    self.pending = None;
                    self.complete = true;
                    StepOutcome::Complete
                }
                (_, _, Some(failure)) => StepOutcome::Fail(failure),
                (HostCallDisposition::Denied, _, _) => fail(FailureCode::HostCallDenied),
                (HostCallDisposition::Cancelled, _, _) => fail(FailureCode::Cancelled),
                _ => fail(FailureCode::HostCallFailed),
            };
        }
        if self.pending.is_some() {
            return StepOutcome::Await;
        }
        let Some(value) = io.input(PortId(0)) else {
            return StepOutcome::Await;
        };
        let Ok(input) = BoundedValueRef::new(value, 16) else {
            return fail(FailureCode::InvalidInput);
        };
        io.consume(PortId(0)).expect("present capture request");
        let request = RequestId(0);
        io.request_host_call(request, HostCallId(0), input)
            .expect("admitted capture request");
        self.pending = Some(request);
        StepOutcome::Progress
    }

    fn retains_host_call_input(&self, _: RequestId, value: ValueRef) -> bool {
        value == self.continuation
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.complete = true;
    }
}

const fn fail(code: FailureCode) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail: 0 })
}

pub(super) fn require_live_for_standing_capture(
    fragment: &conduit_core::PlanFragment,
) -> Result<(), String> {
    if fragment.completion_policy != conduit_core::PlanCompletionPolicy::Live
        && fragment.placements.iter().any(|gear| {
            gear.kind_id.as_str() == conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND
        })
    {
        return Err("standing microphone capture requires a live Play".into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum CaptureSchedule {
    Standing,
    Windowed {
        millis: u32,
        calls_per_window: u32,
        windows: u32,
    },
}

pub(super) struct CaptureStart {
    pub(super) millis: Option<u32>,
    pub(super) window: u32,
}

impl CaptureSchedule {
    pub(super) fn from_placement(placement: &PlannedGear) -> Result<Self, String> {
        use conduit_semantic_catalog::{
            MICROPHONE_PCM_CAPTURE_MILLIS_KEY, MICROPHONE_PCM_CAPTURE_WINDOWS_KEY,
            MICROPHONE_PCM_MAXIMUM_CAPTURE_MILLIS, MICROPHONE_PCM_MAXIMUM_CAPTURE_WINDOWS,
            MICROPHONE_PCM_MAXIMUM_TOTAL_MILLIS,
        };
        if placement.kind_id.as_str()
            == conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND
        {
            return if placement.configuration.is_empty() {
                Ok(Self::Standing)
            } else {
                Err("standing microphone has no capture-window configuration".into())
            };
        }
        let mut millis = None;
        let mut windows = None;
        for entry in &placement.configuration {
            match (entry.key.as_str(), &entry.value) {
                (MICROPHONE_PCM_CAPTURE_MILLIS_KEY, ConfigurationValue::U64(value))
                    if millis.is_none()
                        && (1..=u64::from(MICROPHONE_PCM_MAXIMUM_CAPTURE_MILLIS))
                            .contains(value) =>
                {
                    millis = Some(*value as u32);
                }
                (MICROPHONE_PCM_CAPTURE_WINDOWS_KEY, ConfigurationValue::U64(value))
                    if windows.is_none()
                        && (1..=MICROPHONE_PCM_MAXIMUM_CAPTURE_WINDOWS).contains(value) =>
                {
                    windows = Some(*value as u32);
                }
                _ => return Err("invalid microphone PCM capture schedule".into()),
            }
        }
        let millis = millis.ok_or("microphone PCM capture duration is missing")?;
        let windows = windows.ok_or("microphone PCM capture window count is missing")?;
        if millis * windows > MICROPHONE_PCM_MAXIMUM_TOTAL_MILLIS {
            return Err("microphone PCM aggregate duration exceeds its admitted limit".into());
        }
        Ok(Self::Windowed {
            millis,
            calls_per_window: millis.div_ceil(MICROPHONE_PCM_BLOCK_MILLIS) + 1,
            windows,
        })
    }

    fn ends_window(self, request: RequestId) -> bool {
        matches!(self, Self::Windowed { calls_per_window, .. } if request.0 % calls_per_window == calls_per_window - 1)
    }

    fn next_window(self, request: RequestId) -> Option<RequestId> {
        let Self::Windowed {
            calls_per_window,
            windows,
            ..
        } = self
        else {
            return None;
        };
        (request.0 + 1 < calls_per_window * windows).then_some(RequestId(request.0 + 1))
    }

    pub(super) fn start(self, request: RequestId) -> Option<CaptureStart> {
        match self {
            Self::Standing => (request == RequestId(0)).then_some(CaptureStart {
                millis: None,
                window: 0,
            }),
            Self::Windowed {
                millis,
                calls_per_window,
                windows,
            } => {
                let window = request.0 / calls_per_window;
                (window < windows && request.0 % calls_per_window == 0).then_some(CaptureStart {
                    millis: Some(millis),
                    window,
                })
            }
        }
    }
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let schedule = CaptureSchedule::from_placement(placement)?;
    let offer = match schedule {
        CaptureSchedule::Standing => conduit_std_offers::standing_microphone_pcm_offer(),
        CaptureSchedule::Windowed { .. } => conduit_std_offers::converted_microphone_pcm_offer(),
    };
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || placement.resources.len() != 1
        || placement.authority.len() != 1
    {
        return Err("planned microphone PCM capture does not match std installation".into());
    }
    let calls = match schedule {
        CaptureSchedule::Standing => 1,
        CaptureSchedule::Windowed {
            calls_per_window,
            windows,
            ..
        } => (calls_per_window * windows) as u16,
    };
    Ok(BackBudget {
        value_items: 4,
        value_bytes: 17 + 2 * MICROPHONE_PCM_BLOCK_BYTES,
        host_requests: usize::from(calls),
        sign_items: 16 * calls,
        maximum_value_bytes: MICROPHONE_PCM_BLOCK_BYTES,
    })
}

fn prepare(
    placement: &PlannedGear,
    values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    budget(placement)?;
    let continuation = values
        .store(&[0])
        .map_err(|error| format!("store capture marker: {error:?}"))?;
    Ok(InstalledBack::MicrophonePcm(MicrophonePcmBack {
        continuation,
        pending: None,
        complete: false,
        schedule: CaptureSchedule::from_placement(placement)?,
    }))
}
