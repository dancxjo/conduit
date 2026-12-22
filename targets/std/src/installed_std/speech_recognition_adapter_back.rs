//! Installed std realization of explicit Tongues single-shot/streaming adapters.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, MAXIMUM_PCM_CLIP_FRAMES,
    MAXIMUM_PCM_FRAMES_PER_BLOCK,
};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    ValueRef, ValueStorage,
};

const TARGET_RATE_HZ: u32 = 16_000;
// PCM frames admit sample rates down to 8 kHz. Upsampling to 16 kHz
// therefore produces at most two signed-16 samples per source frame.
const CLIP_FRAME_BYTES: usize = 2;
const CLIP_FRAME_OVERHEAD: usize = 4 + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN;
const CLIP_HEADER_BYTES: usize = 14;
const CLIP_STORAGE_BYTES: usize = CLIP_HEADER_BYTES
    + MAXIMUM_PCM_CLIP_FRAMES as usize * CLIP_FRAME_BYTES
    + (MAXIMUM_PCM_CLIP_FRAMES as usize).div_ceil(MAXIMUM_PCM_FRAMES_PER_BLOCK as usize)
        * CLIP_FRAME_OVERHEAD;
const MAXIMUM_NORMALIZED_BLOCK_BYTES: usize = MAXIMUM_PCM_FRAMES_PER_BLOCK as usize * 2 * 2;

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
    source_frames: u64,
    target_frames: u64,
    window_start_frame: u64,
    window: conduit_tongues::AcousticWindow,
    normalized_block: [u8; MAXIMUM_NORMALIZED_BLOCK_BYTES],
    clip: Vec<u8>,
}

impl SpeechWindowToClipHost {
    pub(super) fn new() -> Self {
        Self {
            source_rate_hz: None,
            source_layout: None,
            source_clock_id: None,
            expected_start_frame: None,
            source_frames: 0,
            target_frames: 0,
            window_start_frame: 0,
            window: conduit_tongues::AcousticWindow::new(MAXIMUM_PCM_CLIP_FRAMES as usize * 2)
                .expect("canonical Whisper turn fits the portable AcousticWindow bound"),
            normalized_block: [0; MAXIMUM_NORMALIZED_BLOCK_BYTES],
            clip: vec![0; CLIP_STORAGE_BYTES],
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
                return Err("speech window PCM profile or clock changed mid-stream".into());
            }
        }
        let next_start_frame = header
            .start_frame
            .checked_add(u64::from(header.frame_count))
            .ok_or("speech window source clock extent overflow")?;

        let source_rate = u64::from(header.sample_rate_hz);
        let source_begin = self.source_frames;
        let source_end = source_begin
            .checked_add(u64::from(header.frame_count))
            .ok_or_else(|| "speech window source extent overflow".to_string())?;
        let target_end = source_end
            .checked_mul(u64::from(TARGET_RATE_HZ))
            .and_then(|value| value.checked_add(source_rate - 1))
            .map(|value| value / source_rate)
            .ok_or_else(|| "speech window target extent overflow".to_string())?;
        if target_end - self.window_start_frame > u64::from(MAXIMUM_PCM_CLIP_FRAMES) {
            return Err("speech recognition window exceeded its finite turn extent".into());
        }

        let channels = usize::from(header.layout.channels());
        let target_items = usize::try_from(target_end - self.target_frames)
            .map_err(|_| "speech window target item count overflow".to_string())?;
        let normalized = self
            .normalized_block
            .get_mut(..target_items * 2)
            .ok_or("normalized speech block exceeded its admitted extent")?;
        for (target, output_sample) in
            (self.target_frames..target_end).zip(normalized.chunks_exact_mut(2))
        {
            let source = target
                .checked_mul(source_rate)
                .map(|value| value / u64::from(TARGET_RATE_HZ))
                .ok_or_else(|| "speech window resampling extent overflow".to_string())?;
            if source < source_begin || source >= source_end {
                return Err("speech window resampling crossed an unretained source block".into());
            }
            let local = usize::try_from(source - source_begin)
                .map_err(|_| "speech window source index overflow".to_string())?;
            let sample = match header.layout {
                PcmChannelLayout::Mono => read_sample(payload, local)?,
                PcmChannelLayout::StereoLeftRight => {
                    let left = i32::from(read_sample(payload, local * channels)?);
                    let right = i32::from(read_sample(payload, local * channels + 1)?);
                    ((left + right) / 2) as i16
                }
            };
            output_sample.copy_from_slice(&sample.to_le_bytes());
        }
        self.window
            .push(normalized)
            .map_err(|error| format!("speech AcousticWindow refused normalized PCM: {error:?}"))?;

        self.source_frames = source_end;
        self.target_frames = target_end;
        self.source_rate_hz = Some(header.sample_rate_hz);
        self.source_layout = Some(header.layout);
        self.source_clock_id = Some(header.clock_id);
        self.expected_start_frame = Some(next_start_frame);
        Ok(())
    }

    /// Finish one clip while preserving the stream clock and resampling phase.
    /// The owning Back independently decides whether the input Flow is closed.
    pub(super) fn finish_window(&mut self) -> Result<&[u8], String> {
        if self.window.retained_bytes() == 0 {
            return Err("speech recognition window closed without audio".into());
        }
        let clock = self
            .source_clock_id
            .ok_or_else(|| "speech recognition window has no source clock".to_string())?;
        let first_frame = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            TARGET_RATE_HZ,
            PcmChannelLayout::Mono,
            1,
            clock,
            self.window_start_frame,
            false,
        )
        .map_err(|error| format!("speech window normalized profile: {error:?}"))?;
        let written = conduit_audio::encode_contiguous_pcm_clip_into(
            first_frame,
            self.window.window(),
            &mut self.clip,
        )
        .map_err(|error| format!("encode speech recognition clip: {error:?}"))?;
        self.window.release();
        self.window_start_frame = self.target_frames;
        Ok(&self.clip[..written])
    }

    pub(super) fn cancel(&mut self) {
        self.window.cancel();
    }
}

pub(super) struct SpeechResultToEventStreamHost;

impl SpeechResultToEventStreamHost {
    fn new() -> Self {
        Self
    }

    pub(super) fn execute(&mut self, input: &[u8]) -> Result<Vec<u8>, String> {
        conduit_tongues::recognition_result_to_terminal_event(input)
            .map_err(|error| format!("adapt recognition result to event stream: {error:?}"))
    }

    pub(super) fn cancel(&mut self) {}
}

pub(super) fn prepare_window_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Vec<Option<SpeechWindowToClipHost>> {
    fragment
        .placements
        .iter()
        .map(|placement| {
            (placement.implementation_id.as_str()
                == conduit_std_offers::SPEECH_WINDOW_TO_CLIP_STD_IMPLEMENTATION)
                .then(SpeechWindowToClipHost::new)
        })
        .collect()
}

pub(super) fn prepare_result_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Vec<Option<SpeechResultToEventStreamHost>> {
    fragment
        .placements
        .iter()
        .map(|placement| {
            (placement.implementation_id.as_str()
                == conduit_std_offers::SPEECH_RESULT_TO_EVENT_STREAM_STD_IMPLEMENTATION)
                .then(SpeechResultToEventStreamHost::new)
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

pub(super) fn validate(
    placement: &PlannedGear,
    offer: &conduit_core::CapabilityOffer,
) -> Result<(), String> {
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
mod tests;
