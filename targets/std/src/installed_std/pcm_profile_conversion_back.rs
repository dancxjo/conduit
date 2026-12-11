//! Exact bounded PCM conversion between admitted speech and audio profiles.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmReplyEvent, PcmSampleRepresentation,
    PCM_REPLY_EVENT_PREFIX_BYTES,
};
use conduit_core::{ConfigurationValue, PlannedGear, PortDirection};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
};

pub(super) const HOST_CALL: &str = conduit_std_offers::AUDIO_CONVERT_PCM_OPERATION;
const SOURCE_RATE: u64 = 22_050;
const TARGET_RATE: u64 = 48_000;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::AUDIO_CONVERT_PCM_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static FLOW_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::AUDIO_CONVERT_PCM_FLOW_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static REPLY_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) fn output_capacity(contract: &str) -> Option<u32> {
    match contract {
        HOST_CALL => Some(conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES),
        conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OPERATION => {
            Some(conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES)
        }
        _ => None,
    }
}

fn reply(placement: &PlannedGear) -> bool {
    placement.implementation_id.as_str()
        == conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION
}

fn flow(placement: &PlannedGear) -> bool {
    reply(placement)
        || placement.implementation_id.as_str()
            == conduit_std_offers::AUDIO_CONVERT_PCM_FLOW_IMPLEMENTATION
}

use super::speech_synthesis_back::cord_probe::CordProbe;

pub(super) struct PcmProfileConversionBack {
    probe: Option<Box<CordProbe>>,
    work: Option<super::audio_stream_budget::AudioStreamBudget>,
    pending: Option<RequestId>,
    maximum_input_bytes: u32,
    next_request: u32,
    emitted: bool,
    closed: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for PcmProfileConversionBack {
    fn step(
        &mut self,
        io: &mut StepIo<PORTS>,
        input_bytes: &StepInputBytes<'_, PORTS>,
    ) -> StepOutcome {
        if self.emitted {
            self.emitted = false;
        }
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_failure(FailureCode::InvalidLifecycle, 3);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    let ready = io.output_ready_for(PortId(0), output.value.byte_len);
                    if let Some(probe) = &mut self.probe {
                        probe.observe(request.0, output.value.byte_len, ready);
                    }
                    if !ready {
                        return StepOutcome::Await;
                    }
                    io.consume_host_completion()
                        .expect("observed PCM conversion completion");
                    io.send(PortId(0), output.value)
                        .expect("ready PCM conversion output");
                    self.pending = None;
                    self.emitted = true;
                    return StepOutcome::Progress;
                }
                (HostCallDisposition::Completed, None, None) => {
                    io.consume_host_completion()
                        .expect("observed empty PCM conversion completion");
                    self.pending = None;
                    return StepOutcome::Progress;
                }
                (_, _, Some(failure)) => return StepOutcome::Fail(failure),
                _ => return step_failure(FailureCode::InvalidLifecycle, 2),
            }
        }

        if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() || self.closed {
                return step_failure(FailureCode::InvalidLifecycle, 3);
            }
            let Ok(input) = BoundedValueRef::new(value, self.maximum_input_bytes) else {
                return step_failure(FailureCode::InvalidInput, 1);
            };
            if self
                .work
                .is_some_and(|work| self.next_request >= work.blocks)
            {
                return step_failure(FailureCode::WorkBudgetExhausted, 15);
            }
            let Some(encoded) = input_bytes.input(PortId(0)) else {
                return step_failure(FailureCode::InvalidInput, 15);
            };
            if let Some(work) = &mut self.work {
                if let Err(failure) = work.frame(encoded) {
                    return StepOutcome::Fail(failure);
                }
            }
            let request = RequestId(self.next_request);
            let Some(next) = self.next_request.checked_add(1) else {
                return step_failure(FailureCode::WorkBudgetExhausted, 1);
            };
            io.consume(PortId(0)).expect("present PCM conversion input");
            io.request_host_call(request, HostCallId(0), input)
                .expect("PCM conversion Host Call");
            self.next_request = next;
            self.pending = Some(request);
            return StepOutcome::Progress;
        }

        if io.input_closed(PortId(0)) && self.pending.is_none() && !self.closed {
            io.consume_closed(PortId(0))
                .expect("observed PCM conversion closure");
            self.closed = true;
            return StepOutcome::Complete;
        }
        StepOutcome::Await
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.closed = true;
    }
}

const fn step_failure(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

impl PcmProfileConversionBack {}

pub(super) struct PcmProfileConversionHost {
    source_clock: Option<u64>,
    source_frames: u64,
    target_frames: u64,
}

impl PcmProfileConversionHost {
    fn new() -> Self {
        Self {
            source_clock: None,
            source_frames: 0,
            target_frames: 0,
        }
    }

    pub(super) fn execute(
        &mut self,
        contract: &str,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> Result<(), Failure> {
        if contract == conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OPERATION {
            self.convert_reply_event(input, output)
        } else {
            self.convert(input, output)
        }
    }

    fn convert_reply_event(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<(), Failure> {
        let event = PcmReplyEvent::decode(input).map_err(|_| Failure {
            code: FailureCode::InvalidInput,
            detail: 10,
        })?;
        let prefix = &input[..PCM_REPLY_EVENT_PREFIX_BYTES];
        let required = match event {
            PcmReplyEvent::Frame { .. } => {
                conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES as usize
            }
            PcmReplyEvent::Completed { .. } => prefix.len(),
        };
        if output.capacity() < required {
            return Err(Failure {
                code: FailureCode::WorkBudgetExhausted,
                detail: 14,
            });
        }
        match event {
            PcmReplyEvent::Frame { encoded, .. } => self.convert_frame(encoded, prefix, output),
            PcmReplyEvent::Completed { reply } => {
                output.clear();
                output.extend_from_slice(prefix);
                if let Ok(stamp) =
                    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                {
                    eprintln!(
                        "conduit-proof playback-end stage=owner-converted-completion reply={reply} epoch_ns={}",
                        stamp.as_nanos()
                    );
                }
                Ok(())
            }
        }
    }

    pub(super) fn convert(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<(), Failure> {
        self.convert_frame(input, &[], output)
    }

    fn convert_frame(
        &mut self,
        input: &[u8],
        prefix: &[u8],
        output: &mut Vec<u8>,
    ) -> Result<(), Failure> {
        let (header, payload) = PcmFrameHeader::decode_frame(input).map_err(|_| Failure {
            code: FailureCode::InvalidInput,
            detail: 10,
        })?;
        let (source_limit, output_limit) = if prefix.is_empty() {
            (
                conduit_std_offers::AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK,
                conduit_std_offers::AUDIO_CONVERT_PCM_OUTPUT_FRAMES,
            )
        } else {
            (
                conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_SOURCE_FRAMES,
                conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_FRAMES,
            )
        };
        if header.representation != PcmSampleRepresentation::Signed16LittleEndian
            || header.sample_rate_hz != SOURCE_RATE as u32
            || header.layout != PcmChannelLayout::Mono
            || header.frame_count > source_limit
            || header.discontinuity
            || header.start_frame != self.source_frames
            || self
                .source_clock
                .is_some_and(|clock| clock != header.clock_id)
        {
            return Err(Failure {
                code: FailureCode::InvalidInput,
                detail: 11,
            });
        }
        let source_end = self
            .source_frames
            .checked_add(u64::from(header.frame_count))
            .ok_or(Failure {
                code: FailureCode::WorkBudgetExhausted,
                detail: 12,
            })?;
        let target_end = source_end
            .checked_mul(TARGET_RATE)
            .and_then(|value| value.checked_add(SOURCE_RATE - 1))
            .map(|value| value / SOURCE_RATE)
            .ok_or(Failure {
                code: FailureCode::WorkBudgetExhausted,
                detail: 12,
            })?;
        let frame_count = u16::try_from(target_end - self.target_frames).map_err(|_| Failure {
            code: FailureCode::WorkBudgetExhausted,
            detail: 13,
        })?;
        if frame_count == 0 || frame_count > output_limit {
            return Err(Failure {
                code: FailureCode::WorkBudgetExhausted,
                detail: 14,
            });
        }
        let output_header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            TARGET_RATE as u32,
            PcmChannelLayout::StereoLeftRight,
            frame_count,
            crate::hosted_audio::SOURCE_CLOCK_ID,
            self.target_frames,
            false,
        )
        .map_err(|_| Failure {
            code: FailureCode::InvalidInput,
            detail: 15,
        })?;
        output.clear();
        output.extend_from_slice(prefix);
        output.extend_from_slice(&output_header.encode());
        for target_frame in self.target_frames..target_end {
            let source_frame = target_frame * SOURCE_RATE / TARGET_RATE;
            let local =
                usize::try_from(source_frame - self.source_frames).map_err(|_| Failure {
                    code: FailureCode::InvalidInput,
                    detail: 16,
                })?;
            let offset = local * 2;
            let sample = payload.get(offset..offset + 2).ok_or(Failure {
                code: FailureCode::InvalidInput,
                detail: 17,
            })?;
            output.extend_from_slice(sample);
            output.extend_from_slice(sample);
        }
        self.source_clock.get_or_insert(header.clock_id);
        self.source_frames = source_end;
        self.target_frames = target_end;
        Ok(())
    }
}

pub(super) fn prepare_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Vec<Option<PcmProfileConversionHost>> {
    fragment
        .placements
        .iter()
        .map(|placement| {
            (flow(placement)
                || placement.implementation_id.as_str()
                    == conduit_std_offers::AUDIO_CONVERT_PCM_IMPLEMENTATION)
                .then(PcmProfileConversionHost::new)
        })
        .collect()
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    let call = &placement.host_calls[0];
    Ok(BackBudget {
        value_items: 2,
        value_bytes: call.maximum_input_bytes + call.maximum_output_bytes,
        host_requests: if flow(placement) {
            1
        } else {
            super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?.blocks
                as usize
        },
        sign_items: 64,
        maximum_value_bytes: call.maximum_output_bytes,
    })
}

fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    Ok(InstalledBack::PcmProfileConversion(
        PcmProfileConversionBack {
            probe: reply(placement).then(|| CordProbe::prepare("conversion")),
            work: if flow(placement) {
                None
            } else {
                Some(super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?)
            },
            pending: None,
            maximum_input_bytes: placement.host_calls[0].maximum_input_bytes,
            next_request: 0,
            emitted: false,
            closed: false,
        },
    ))
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = if reply(placement) {
        conduit_std_offers::audio_convert_pcm_reply_offer_ref()
    } else if flow(placement) {
        conduit_std_offers::audio_convert_pcm_flow_offer_ref()
    } else {
        conduit_std_offers::audio_convert_pcm_profile_offer_ref()
    };
    let exact_configuration = placement.configuration.iter().any(|entry| {
        entry.key.as_str() == conduit_semantic_catalog::AUDIO_CONVERT_OUTPUT_RATE_KEY
            && entry.value == ConfigurationValue::U64(TARGET_RATE)
    }) && placement.configuration.iter().any(|entry| {
        entry.key.as_str() == conduit_semantic_catalog::AUDIO_CONVERT_OUTPUT_LAYOUT_KEY
            && matches!(&entry.value, ConfigurationValue::Text(layout) if layout == "stereo-left-right")
    });
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || placement.inputs.len() != 1
        || placement.outputs.len() != 1
        || placement.inputs[0].direction != PortDirection::Input
        || placement.outputs[0].direction != PortDirection::Output
        || placement.configuration.len() != if flow(placement) { 2 } else { 4 }
        || !exact_configuration
    {
        return Err("planned PCM conversion does not match the exact installed profile".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod funded_test;
