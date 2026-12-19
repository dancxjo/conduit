//! Per-placement synthesis ownership and bounded pull-based PCM delivery.
use super::{speech_synthesis_back, InstalledScheduler};
use crate::hosted_speech_synthesis::{
    streaming::{SpeechRead, StreamingSpeech},
    EspeakSpeechAdapter,
};
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use conduit_core::{PlanFragment, PlannedGear};
use conduit_kernel::{
    scheduler::{HostCallCancellation, HostCallRequest},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallOutcome,
};

pub(super) enum SpeechHost<'a> {
    Streaming(Box<StreamingHost<'a>>),
    Proof(speech_synthesis_back::FakeSpeechHost),
    Espeak {
        adapter: &'a EspeakSpeechAdapter,
        placement: &'a PlannedGear,
        pcm: Vec<u8>,
        block: Vec<u8>,
        maximum: usize,
        next: Option<usize>,
    },
}

pub(super) fn prepare_hosts<'a>(
    fragment: &'a PlanFragment,
    adapter: Option<&'a EspeakSpeechAdapter>,
) -> Result<Vec<Option<SpeechHost<'a>>>, String> {
    let proof = speech_synthesis_back::prepare_fake_hosts(fragment)?;
    fragment
        .placements
        .iter()
        .zip(proof)
        .map(|(placement, proof)| {
            if let Some(proof) = proof {
                return Ok(Some(SpeechHost::Proof(proof)));
            }
            if matches!(
                placement.implementation_id.as_str(),
                conduit_std_offers::ESPEAK_STREAM_IMPLEMENTATION
                    | conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
            ) {
                let adapter = adapter.ok_or("planned eSpeak stream provider is not initialized")?;
                return StreamingSpeech::prepare(adapter, placement)
                    .map(|stream| {
                        Some(SpeechHost::Streaming(Box::new(StreamingHost {
                            stream,
                            pending: None,
                        })))
                    })
                    .map_err(|e| e.to_string());
            }
            if placement.implementation_id.as_str()
                != conduit_std_offers::ESPEAK_SPEECH_IMPLEMENTATION
            {
                return Ok(None);
            }
            speech_synthesis_back::validate(placement)?;
            let adapter = adapter.ok_or("planned eSpeak provider is not initialized")?;
            adapter
                .validate_placement(placement)
                .map_err(|error| format!("speech provider admission: {error:?}"))?;
            Ok(Some(SpeechHost::Espeak {
                adapter,
                placement,
                pcm: Vec::with_capacity(conduit_tongues::MAXIMUM_PCM_BYTES as usize),
                block: Vec::with_capacity(conduit_std_offers::SPEECH_PCM_BLOCK_BYTES as usize),
                maximum: speech_synthesis_back::maximum_output_bytes(placement)? as usize,
                next: None,
            }))
        })
        .collect()
}

impl SpeechHost<'_> {
    fn next(
        &mut self,
        input: &[u8],
        control: &crate::RunControl,
    ) -> Result<Option<&[u8]>, (HostCallDisposition, Failure)> {
        match self {
            Self::Streaming(_) => unreachable!("streaming speech uses the polled Host Call"),
            Self::Proof(host) => host
                .execute(input)
                .map_err(|_| failed(FailureCode::InvalidInput, 1)),
            Self::Espeak {
                adapter,
                placement,
                pcm,
                block,
                maximum,
                next,
            } => {
                if next.is_none() {
                    adapter
                        .synthesize_into(placement, input, pcm, || control.stop_requested())
                        .map_err(|error| error.host_failure())?;
                    if pcm.is_empty() || pcm.len() > *maximum || pcm.len() % 2 != 0 {
                        return Err(failed(FailureCode::WorkBudgetExhausted, 2));
                    }
                    *next = Some(0);
                } else if input != [0] {
                    return Err(failed(FailureCode::InvalidInput, 3));
                }
                let start = next.expect("synthesis initialized its bounded PCM");
                if start == pcm.len() {
                    *next = None;
                    pcm.clear();
                    return Ok(None);
                }
                let end = (start + usize::from(conduit_std_offers::SPEECH_FRAMES_PER_BLOCK) * 2)
                    .min(pcm.len());
                let header = PcmFrameHeader::new(
                    PcmSampleRepresentation::Signed16LittleEndian,
                    22_050,
                    PcmChannelLayout::Mono,
                    ((end - start) / 2) as u16,
                    0x4553_5045_414b,
                    (start / 2) as u64,
                    false,
                )
                .map_err(|_| failed(FailureCode::InvalidInput, 4))?;
                block.clear();
                block.extend_from_slice(&header.encode());
                block.extend_from_slice(&pcm[start..end]);
                *next = Some(end);
                Ok(Some(block))
            }
        }
    }

    pub(super) fn complete(
        &mut self,
        scheduler: &mut InstalledScheduler,
        request: HostCallRequest,
        maximum_output_bytes: u32,
        control: &crate::RunControl,
    ) -> Result<(), String> {
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read synthesis input: {error:?}"))?;
        let result = match self {
            Self::Streaming(host) => {
                if host.pending.is_some() {
                    return Err("speech placement already has a pending Host Call".into());
                }
                let step = host
                    .stream
                    .poll_next(Some(input), || control.stop_requested());
                return host.settle(step, request, maximum_output_bytes, scheduler);
            }
            _ => self.next(input, control),
        };
        complete_call(result, request, maximum_output_bytes, scheduler)
    }
}

pub(super) struct StreamingHost<'a> {
    stream: StreamingSpeech<'a>,
    pending: Option<(HostCallRequest, u32)>,
}

impl StreamingHost<'_> {
    fn settle(
        &mut self,
        step: Result<SpeechRead, crate::hosted_speech_synthesis::EspeakFailure>,
        request: HostCallRequest,
        maximum_output_bytes: u32,
        scheduler: &mut InstalledScheduler,
    ) -> Result<(), String> {
        let result = match step {
            Ok(SpeechRead::Pending | SpeechRead::Progress) => {
                self.pending = Some((request, maximum_output_bytes));
                return Ok(());
            }
            Ok(SpeechRead::Block) => Ok(Some(self.stream.block())),
            Ok(SpeechRead::End) => Ok(None),
            Err(error) => Err(error.host_failure()),
        };
        self.pending = None;
        complete_call(result, request, maximum_output_bytes, scheduler)
    }
}

pub(super) fn is_operation(contract: &str) -> bool {
    matches!(
        contract,
        conduit_std_offers::DETERMINISTIC_SPEECH_OPERATION
            | conduit_std_offers::ESPEAK_SPEECH_OPERATION
            | conduit_std_offers::ESPEAK_STREAM_OPERATION
            | conduit_std_offers::RYAN_STREAM_OPERATION
    )
}

pub(super) fn poll_hosts(
    hosts: &mut [Option<SpeechHost<'_>>],
    scheduler: &mut InstalledScheduler,
    control: &crate::RunControl,
) -> Result<(), String> {
    for host in hosts.iter_mut().filter_map(Option::as_mut) {
        if let SpeechHost::Streaming(host) = host {
            if let Some((request, maximum_output_bytes)) = host.pending {
                let step = host.stream.poll_next(None, || control.stop_requested());
                host.settle(step, request, maximum_output_bytes, scheduler)?;
            }
        }
    }
    Ok(())
}

pub(super) fn has_pending(hosts: &[Option<SpeechHost<'_>>]) -> bool {
    hosts
        .iter()
        .any(|host| matches!(host, Some(SpeechHost::Streaming(host)) if host.pending.is_some()))
}

pub(super) fn cancel(hosts: &mut [Option<SpeechHost<'_>>], cancellation: HostCallCancellation) {
    if let Some(Some(SpeechHost::Streaming(host))) = hosts.get_mut(usize::from(cancellation.node.0))
    {
        if host.pending.is_some_and(|(request, _)| {
            request.request == cancellation.request && request.call == cancellation.call
        }) {
            host.pending = None;
            host.stream.cancel();
        }
    }
}

fn complete_call(
    result: Result<Option<&[u8]>, (HostCallDisposition, Failure)>,
    request: HostCallRequest,
    maximum_output_bytes: u32,
    scheduler: &mut InstalledScheduler,
) -> Result<(), String> {
    let outcome = match result {
        Ok(block) => {
            let output = block
                .map(|block| {
                    let value = scheduler
                        .store_host_value(block)
                        .map_err(|error| format!("store speech PCM: {error:?}"))?;
                    BoundedValueRef::new(value, maximum_output_bytes)
                        .map_err(|error| format!("bound speech PCM: {error:?}"))
                })
                .transpose()?;
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output,
                failure: None,
            }
        }
        Err((disposition, failure)) => HostCallOutcome {
            disposition,
            output: None,
            failure: Some(failure),
        },
    };
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("complete speech synthesis: {error:?}"))
}

const fn failed(code: FailureCode, detail: u16) -> (HostCallDisposition, Failure) {
    (HostCallDisposition::Failed, Failure { code, detail })
}
