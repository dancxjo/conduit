//! Installed std realization of explicit Tongues single-shot/streaming adapters.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, MAXIMUM_PCM_CLIP_BYTES,
    MAXIMUM_PCM_CLIP_FRAMES,
};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    ValueRef, ValueStorage,
};

const TARGET_RATE_HZ: u32 = 16_000;
const WINDOW_PCM_BYTES: usize = MAXIMUM_PCM_CLIP_FRAMES as usize * 2;

pub(super) static WINDOW_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::SPEECH_WINDOW_TO_CLIP_STD_IMPLEMENTATION,
    budget: window_budget,
    prepare: prepare_window,
};

pub(super) static RESULT_STREAM_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::SPEECH_RESULT_TO_EVENT_STREAM_STD_IMPLEMENTATION,
    budget: result_budget,
    prepare: prepare_result_stream,
};

pub(super) struct SpeechWindowToClipBack {
    pending: Option<RequestId>,
    next_request: u32,
    trigger: ValueRef,
    closing: bool,
    emitted: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for SpeechWindowToClipBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.emitted {
            return StepOutcome::Complete;
        }
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_fail(FailureCode::InvalidLifecycle, 6);
            }
            if self.closing {
                match (outcome.disposition, outcome.output, outcome.failure) {
                    (HostCallDisposition::Completed, Some(output), None) => {
                        if !io.output_ready_for(PortId(0), output.value.byte_len) {
                            return StepOutcome::Await;
                        }
                        io.consume_host_completion()
                            .expect("observed speech window close completion");
                        io.send(PortId(0), output.value)
                            .expect("ready speech clip output");
                        self.pending = None;
                        self.emitted = true;
                        StepOutcome::Progress
                    }
                    (HostCallDisposition::Cancelled, _, _) => step_fail(FailureCode::Cancelled, 0),
                    (_, _, Some(failure)) => StepOutcome::Fail(failure),
                    _ => step_fail(FailureCode::InvalidLifecycle, 5),
                }
            } else {
                match (outcome.disposition, outcome.output, outcome.failure) {
                    (HostCallDisposition::Completed, None, None) => {
                        io.consume_host_completion()
                            .expect("observed speech window append completion");
                        self.pending = None;
                        StepOutcome::Progress
                    }
                    (HostCallDisposition::Cancelled, _, _) => step_fail(FailureCode::Cancelled, 0),
                    (_, _, Some(failure)) => StepOutcome::Fail(failure),
                    _ => step_fail(FailureCode::InvalidLifecycle, 3),
                }
            }
        } else if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() || self.closing {
                return step_fail(FailureCode::InvalidLifecycle, 6);
            }
            let Ok(input) = BoundedValueRef::new(
                value,
                conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                    + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32,
            ) else {
                return step_fail(FailureCode::InvalidInput, 1);
            };
            let request = RequestId(self.next_request);
            let Some(next) = self.next_request.checked_add(1) else {
                return step_fail(FailureCode::StorageExhausted, 2);
            };
            io.consume(PortId(0)).expect("present speech PCM frame");
            io.request_host_call(request, HostCallId(1), input)
                .expect("speech window append Host Call");
            self.next_request = next;
            self.pending = Some(request);
            StepOutcome::Progress
        } else if io.input_closed(PortId(0)) && self.pending.is_none() && !self.closing {
            let request = RequestId(self.next_request);
            let input = BoundedValueRef::new(self.trigger, 1)
                .expect("speech window close trigger is one byte");
            io.consume_closed(PortId(0))
                .expect("observed speech PCM closure");
            io.request_host_call(request, HostCallId(0), input)
                .expect("speech window close Host Call");
            self.closing = true;
            self.pending = Some(request);
            StepOutcome::Progress
        } else {
            StepOutcome::Await
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.closing = true;
    }
}

impl SpeechWindowToClipBack {}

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

pub(super) struct SpeechResultToEventStreamBack {
    pending: Option<RequestId>,
    emitted: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for SpeechResultToEventStreamBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.emitted {
            return StepOutcome::Complete;
        }
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_fail(FailureCode::InvalidLifecycle, 22);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    if !io.output_ready_for(PortId(0), output.value.byte_len) {
                        return StepOutcome::Await;
                    }
                    io.consume_host_completion()
                        .expect("observed speech result adaptation completion");
                    io.send(PortId(0), output.value)
                        .expect("ready recognition event output");
                    self.pending = None;
                    self.emitted = true;
                    StepOutcome::Progress
                }
                (HostCallDisposition::Cancelled, _, _) => step_fail(FailureCode::Cancelled, 0),
                (_, _, Some(failure)) => StepOutcome::Fail(failure),
                _ => step_fail(FailureCode::InvalidLifecycle, 21),
            }
        } else if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() {
                return step_fail(FailureCode::InvalidLifecycle, 22);
            }
            let Ok(input) = BoundedValueRef::new(
                value,
                conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
            ) else {
                return step_fail(FailureCode::InvalidInput, 20);
            };
            io.consume(PortId(0))
                .expect("present speech recognition result");
            io.request_host_call(RequestId(0), HostCallId(0), input)
                .expect("speech result adaptation Host Call");
            self.pending = Some(RequestId(0));
            StepOutcome::Progress
        } else {
            StepOutcome::Await
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
    }
}

const fn step_fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

impl SpeechResultToEventStreamBack {}

pub(super) struct SpeechWindowToClipHost {
    source_rate_hz: Option<u32>,
    source_layout: Option<PcmChannelLayout>,
    source_clock_id: Option<u64>,
    expected_start_frame: Option<u64>,
    normalized_start_frame: Option<u64>,
    window: conduit_tongues::AcousticWindow,
    normalized: Vec<u8>,
    encoded: Box<[u8]>,
}

impl SpeechWindowToClipHost {
    fn new() -> Self {
        Self {
            source_rate_hz: None,
            source_layout: None,
            source_clock_id: None,
            expected_start_frame: None,
            normalized_start_frame: None,
            window: conduit_tongues::AcousticWindow::new(WINDOW_PCM_BYTES)
                .expect("canonical Whisper turn fits the portable AcousticWindow bound"),
            normalized: Vec::with_capacity(WINDOW_PCM_BYTES),
            encoded: vec![0; MAXIMUM_PCM_CLIP_BYTES].into_boxed_slice(),
        }
    }

    pub(super) fn push(&mut self, input: &[u8]) -> Result<(), String> {
        let (header, payload) = PcmFrameHeader::decode_frame(input)
            .map_err(|error| format!("speech window PCM frame: {error:?}"))?;
        if header.representation != PcmSampleRepresentation::Signed16LittleEndian
            || header.discontinuity
        {
            return Err("speech window requires contiguous signed-16 PCM".into());
        }
        if let Some(rate) = self.source_rate_hz {
            if rate != header.sample_rate_hz
                || self.source_layout != Some(header.layout)
                || self.source_clock_id != Some(header.clock_id)
                || self.expected_start_frame != Some(header.start_frame)
            {
                return Err("speech window PCM profile or clock changed mid-turn".into());
            }
        }

        let source_rate = u128::from(header.sample_rate_hz);
        let target_rate = u128::from(TARGET_RATE_HZ);
        let source_begin = header.start_frame;
        let source_end = source_begin
            .checked_add(u64::from(header.frame_count))
            .ok_or_else(|| "speech window source extent overflow".to_string())?;
        // Each source extent owns exactly the points on the 16 kHz grid that
        // map into it, preserving position even when a window starts mid-clock.
        let project = |position| {
            u64::try_from((u128::from(position) * target_rate).div_ceil(source_rate))
                .map_err(|_| "speech window target extent overflow".to_string())
        };
        let target_begin = project(source_begin)?;
        let target_end = project(source_end)?;
        let available_frames = (WINDOW_PCM_BYTES - self.window.retained_bytes()) / 2;
        if target_end - target_begin > available_frames as u64 {
            return Err("speech recognition window exceeded its finite turn extent".into());
        }

        let channels = usize::from(header.layout.channels());
        self.normalized.clear();
        for target in target_begin..target_end {
            let source = (u128::from(target) * source_rate) / target_rate;
            let local = usize::try_from(source - u128::from(source_begin))
                .map_err(|_| "speech window source index overflow".to_string())?;
            let sample = match header.layout {
                PcmChannelLayout::Mono => read_sample(payload, local)?,
                PcmChannelLayout::StereoLeftRight => {
                    let left = i32::from(read_sample(payload, local * channels)?);
                    let right = i32::from(read_sample(payload, local * channels + 1)?);
                    ((left + right) / 2) as i16
                }
            };
            self.normalized.extend_from_slice(&sample.to_le_bytes());
        }
        self.window
            .push(&self.normalized)
            .map_err(|error| format!("speech AcousticWindow refused normalized PCM: {error:?}"))?;

        self.source_rate_hz = Some(header.sample_rate_hz);
        self.source_layout = Some(header.layout);
        self.source_clock_id = Some(header.clock_id);
        self.expected_start_frame = Some(source_end);
        self.normalized_start_frame.get_or_insert(target_begin);
        Ok(())
    }

    pub(super) fn close(&mut self) -> Result<&[u8], String> {
        if self.window.retained_bytes() == 0 {
            return Err("speech recognition window closed without audio".into());
        }
        let clock = self
            .source_clock_id
            .ok_or_else(|| "speech recognition window has no source clock".to_string())?;
        let raw = self.window.window();
        if !raw.len().is_multiple_of(2) {
            return Err("speech AcousticWindow retained a partial signed-16 sample".into());
        }
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            TARGET_RATE_HZ,
            PcmChannelLayout::Mono,
            1,
            clock,
            self.normalized_start_frame
                .ok_or("speech recognition window has no starting frame")?,
            false,
        )
        .map_err(|error| format!("speech window normalized header: {error:?}"))?;
        let extent = conduit_audio::encode_contiguous_pcm_clip_into(header, raw, &mut self.encoded)
            .map_err(|error| format!("encode speech recognition clip: {error:?}"))?;
        self.window.release();
        Ok(&self.encoded[..extent])
    }

    pub(super) fn cancel(&mut self) {
        self.window.cancel();
    }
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

fn selects_window(placement: &conduit_core::PlannedGear) -> bool {
    placement.implementation_id.as_str()
        == conduit_std_offers::SPEECH_WINDOW_TO_CLIP_STD_IMPLEMENTATION
}

pub(super) fn window_hosts_backing_bytes(
    fragment: &conduit_core::PlanFragment,
) -> Result<usize, String> {
    let count = fragment
        .placements
        .iter()
        .filter(|placement| selects_window(placement))
        .count();
    if count == 0 {
        return Ok(0);
    }
    count
        .checked_mul(2 * WINDOW_PCM_BYTES + MAXIMUM_PCM_CLIP_BYTES)
        .and_then(|windows| {
            fragment
                .placements
                .len()
                .checked_mul(core::mem::size_of::<Option<SpeechWindowToClipHost>>())
                .and_then(|hosts| hosts.checked_add(windows))
        })
        .ok_or_else(|| "speech window owned backing overflow".into())
}

pub(super) fn prepare_window_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Vec<Option<SpeechWindowToClipHost>> {
    if !fragment.placements.iter().any(selects_window) {
        return Vec::new();
    }
    fragment
        .placements
        .iter()
        .map(|placement| selects_window(placement).then(SpeechWindowToClipHost::new))
        .collect()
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

fn read_sample(payload: &[u8], sample_index: usize) -> Result<i16, String> {
    let offset = sample_index
        .checked_mul(2)
        .ok_or_else(|| "speech sample offset overflow".to_string())?;
    let bytes = payload
        .get(offset..offset + 2)
        .ok_or_else(|| "speech PCM sample is outside its frame".to_string())?;
    Ok(i16::from_le_bytes([bytes[0], bytes[1]]))
}

fn window_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate_window(placement)?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32 + 1,
        host_requests: conduit_tongues::MAXIMUM_ACOUSTIC_WINDOW_ITEMS + 1,
        sign_items: 64,
        maximum_value_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
    })
}

fn result_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate_result(placement)?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: (conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES
            + conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES) as u32,
        host_requests: 1,
        sign_items: 16,
        maximum_value_bytes: conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
    })
}

fn prepare_window(
    placement: &PlannedGear,
    values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate_window(placement)?;
    let trigger = values
        .store(&[0])
        .map_err(|error| format!("store speech window close trigger: {error:?}"))?;
    Ok(InstalledBack::SpeechWindowToClip(SpeechWindowToClipBack {
        pending: None,
        next_request: 0,
        trigger,
        closing: false,
        emitted: false,
    }))
}

fn prepare_result_stream(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate_result(placement)?;
    Ok(InstalledBack::SpeechResultToEventStream(
        SpeechResultToEventStreamBack {
            pending: None,
            emitted: false,
        },
    ))
}

fn validate_window(placement: &PlannedGear) -> Result<(), String> {
    validate(
        placement,
        &conduit_std_offers::speech_window_to_clip_std_offer(),
    )
}

fn validate_result(placement: &PlannedGear) -> Result<(), String> {
    validate(
        placement,
        &conduit_std_offers::speech_result_to_event_stream_std_offer(),
    )
}

fn validate(placement: &PlannedGear, offer: &conduit_core::CapabilityOffer) -> Result<(), String> {
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.host_calls != offer.host_calls
        || placement.limits != offer.limits
        || !placement.configuration.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
    {
        return Err("planned speech recognition adapter differs from installed realization".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "speech_recognition_adapter_back/tests.rs"]
mod tests;
