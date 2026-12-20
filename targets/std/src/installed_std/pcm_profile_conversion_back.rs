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

pub(super) fn handles(operation: &str) -> bool {
    matches!(
        operation,
        conduit_std_offers::AUDIO_CONVERT_PCM_OPERATION
            | conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OPERATION
    )
}

pub(super) fn implements(implementation: &str) -> bool {
    matches!(
        implementation,
        conduit_std_offers::AUDIO_CONVERT_PCM_IMPLEMENTATION
            | conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION
    )
}
const SOURCE_RATE: u64 = 22_050;
const TARGET_RATE: u64 = 48_000;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::AUDIO_CONVERT_PCM_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static REPLY_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct PcmProfileConversionBack {
    maximum_input: u32,
    replies: bool,
    work: super::audio_stream_budget::AudioStreamBudget,
    pending: Option<RequestId>,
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
                    if !io.output_ready_for(PortId(0), output.value.byte_len) {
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

        if self.pending.is_some() {
            return StepOutcome::Await;
        }
        if let Some(value) = io.input(PortId(0)) {
            if self.closed {
                return step_failure(FailureCode::InvalidLifecycle, 3);
            }
            let Ok(input) = BoundedValueRef::new(value, self.maximum_input) else {
                return step_failure(FailureCode::InvalidInput, 1);
            };
            if self.next_request >= self.work.blocks {
                return step_failure(FailureCode::WorkBudgetExhausted, 15);
            }
            let Some(encoded) = input_bytes.input(PortId(0)) else {
                return step_failure(FailureCode::InvalidInput, 15);
            };
            let frame = if self.replies {
                match PcmReplyEvent::decode(encoded) {
                    Ok(PcmReplyEvent::Frame { encoded, .. }) => Some(encoded),
                    Ok(
                        PcmReplyEvent::Completed { .. } | PcmReplyEvent::SegmentCompleted { .. },
                    ) => None,
                    Err(_) => return step_failure(FailureCode::InvalidInput, 15),
                }
            } else {
                Some(encoded)
            };
            if let Some(frame) = frame {
                if let Err(failure) = self.work.frame(frame) {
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

        if io.input_closed(PortId(0)) && !self.closed {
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
    reply: Option<u64>,
    source_clock: Option<u64>,
    source_frames: u64,
    target_frames: u64,
}

impl PcmProfileConversionHost {
    fn new(reply: Option<u64>) -> Self {
        Self {
            reply,
            source_clock: None,
            source_frames: 0,
            target_frames: 0,
        }
    }

    pub(super) fn complete(
        &mut self,
        scheduler: &mut super::InstalledScheduler,
        request: conduit_kernel::scheduler::HostCallRequest,
        output: &mut Vec<u8>,
        maximum_output_bytes: u32,
    ) -> Result<(), String> {
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read PCM conversion input: {error:?}"))?;
        let outcome = match self.convert(input, output) {
            Ok(()) => {
                let value = scheduler
                    .store_host_value(output)
                    .map_err(|error| format!("store converted PCM: {error:?}"))?;
                conduit_kernel::HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(
                        BoundedValueRef::new(value, maximum_output_bytes)
                            .map_err(|error| format!("bound converted PCM: {error:?}"))?,
                    ),
                    failure: None,
                }
            }
            Err(failure) => conduit_kernel::HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(failure),
            },
        };
        scheduler
            .complete_host_call(request.node, request.request, outcome)
            .map_err(|error| format!("complete PCM conversion: {error:?}"))
    }

    pub(super) fn convert(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<(), Failure> {
        let Some(next) = self.reply else {
            return self.convert_frame(input, &[], output);
        };
        let invalid = Failure {
            code: FailureCode::InvalidInput,
            detail: 18,
        };
        match PcmReplyEvent::decode(input).map_err(|_| invalid)? {
            PcmReplyEvent::Frame { reply, encoded } if reply == next => {
                self.convert_frame(encoded, &input[..PCM_REPLY_EVENT_PREFIX_BYTES], output)
            }
            PcmReplyEvent::SegmentCompleted { reply, .. } if reply == next => {
                output.clear();
                output.extend_from_slice(input);
                Ok(())
            }
            PcmReplyEvent::Completed { reply } if reply == next => {
                let next = next.checked_add(1).ok_or(Failure {
                    code: FailureCode::IdentityCapacityExhausted,
                    detail: 18,
                })?;
                output.clear();
                output.extend_from_slice(input);
                *self = Self::new(Some(next));
                Ok(())
            }
            _ => Err(invalid),
        }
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
        let (maximum_source_frames, maximum_target_frames) = if self.reply.is_some() {
            (
                conduit_std_offers::RYAN_REPLY_FRAMES_PER_BLOCK,
                conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_FRAMES,
            )
        } else {
            (
                conduit_std_offers::SPEECH_FRAMES_PER_BLOCK,
                conduit_std_offers::AUDIO_CONVERT_PCM_OUTPUT_FRAMES,
            )
        };
        if header.representation != PcmSampleRepresentation::Signed16LittleEndian
            || header.sample_rate_hz != SOURCE_RATE as u32
            || header.layout != PcmChannelLayout::Mono
            || header.frame_count > maximum_source_frames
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
        self.source_clock.get_or_insert(header.clock_id);
        let source_end = self.source_frames + u64::from(header.frame_count);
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
        if frame_count == 0 || frame_count > maximum_target_frames {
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
            let implementation = placement.implementation_id.as_str();
            implements(implementation).then(|| {
                PcmProfileConversionHost::new(
                    (implementation == conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION)
                        .then_some(0),
                )
            })
        })
        .collect()
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: placement.host_calls[0].maximum_input_bytes
            + placement.host_calls[0].maximum_output_bytes,
        host_requests: super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?
            .blocks as usize,
        sign_items: 64,
        maximum_value_bytes: placement.host_calls[0].maximum_output_bytes,
    })
}

fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    Ok(InstalledBack::PcmProfileConversion(
        PcmProfileConversionBack {
            maximum_input: placement.host_calls[0].maximum_input_bytes,
            replies: placement.implementation_id.as_str()
                == conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION,
            work: super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?,
            pending: None,
            next_request: 0,
            emitted: false,
            closed: false,
        },
    ))
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = if placement.implementation_id.as_str()
        == conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION
    {
        conduit_std_offers::audio_convert_pcm_reply_offer_ref()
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
        || placement.configuration.len() != 4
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
