//! Bounded synthesis pulls on the original selected member Voice Back.
use super::super::speech_synthesis_host::complete_pcm;
use super::InstalledRemoteFragment;
use crate::hosted_speech_synthesis::{
    streaming::StreamingSpeech, EspeakFailure, EspeakSpeechAdapter,
};
use conduit_core::{PlanFragment, PlannedGear};
use conduit_kernel::scheduler::{HostCallCancellation, HostCallRequest};
use conduit_kernel::NodeId;
use std::task::Poll;

pub(super) type Streams = Vec<Stream>;

pub(super) struct Stream {
    node: NodeId,
    provider: [u8; 64],
    speech: StreamingSpeech,
    pending: Option<(HostCallRequest, u32)>,
}

fn selected(fragment: &PlanFragment) -> impl Iterator<Item = &PlannedGear> + Clone {
    fragment.placements.iter().filter(|placement| {
        matches!(
            placement.implementation_id.as_str(),
            conduit_std_offers::ESPEAK_STREAM_IMPLEMENTATION
                | conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
                | conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION
        )
    })
}

impl InstalledRemoteFragment {
    /// Whether this selected member Drive advances a prepared speech stream.
    pub fn has_member_streaming_speech(&self) -> bool {
        !self.speech_streams.is_empty()
    }

    pub fn member_ryan_voice_is_ready(&self, placement: &conduit_core::PlacementId) -> bool {
        self.speech_streams.iter().any(|stream| {
            self.lowered.identity.placement_for_node(stream.node) == Some(placement)
                && stream.speech.ryan_is_ready()
        })
    }

    pub(crate) fn speech_stream_backing_bytes(
        fragment: &PlanFragment,
        adapter: Option<&EspeakSpeechAdapter>,
    ) -> Result<usize, String> {
        let count = selected(fragment).count();
        if count == 0 {
            return Ok(0);
        }
        let adapter = adapter.ok_or("remote speech stream has no installed provider")?;
        StreamingSpeech::admitted_backing_bytes(adapter)?
            .checked_add(core::mem::size_of::<Stream>())
            .and_then(|bytes| bytes.checked_mul(count))
            .ok_or_else(|| "speech stream backing overflow".into())
    }

    pub(crate) fn prepare_speech_streams(
        &mut self,
        fragment: &PlanFragment,
        adapter: Option<&EspeakSpeechAdapter>,
    ) -> Result<(), String> {
        let placements = selected(fragment);
        let mut streams = Vec::with_capacity(placements.clone().count());
        for placement in placements {
            let adapter = adapter.ok_or("remote speech stream requires an installed voice")?;
            let provider = adapter
                .provider_sha256()
                .as_bytes()
                .try_into()
                .map_err(|_| "remote speech provider requires a canonical digest")?;
            let node = self
                .lowered
                .identity
                .node_for_placement(&placement.placement_id)
                .ok_or("remote speech stream has no exact lowered node")?;
            let speech = StreamingSpeech::prepare(adapter, placement)
                .map_err(|error| format!("remote speech stream preparation: {error:?}"))?;
            streams.push(Stream {
                node,
                provider,
                speech,
                pending: None,
            });
        }
        self.speech_streams = streams;
        Ok(())
    }

    pub(crate) fn begin_speech_pull(
        &mut self,
        request: HostCallRequest,
        adapter: Option<&EspeakSpeechAdapter>,
        stopped: impl Fn() -> bool,
    ) -> Result<bool, String> {
        let Some(stream) = self
            .speech_streams
            .iter_mut()
            .find(|stream| stream.node == request.node)
        else {
            return Ok(false);
        };
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|op| {
                op.node == request.node
                    && op.call == request.call
                    && matches!(
                        op.contract_id.as_str(),
                        conduit_std_offers::ESPEAK_STREAM_OPERATION
                            | conduit_std_offers::RYAN_STREAM_OPERATION
                            | conduit_std_offers::RYAN_REPLY_STREAM_OPERATION
                    )
            })
            .ok_or("remote speech request differs from its selected operation")?;
        if stream.pending.is_some() {
            return Err("remote speech already retains a request for this node".into());
        }
        let maximum = operation.binding.maximum_output_bytes;
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote speech input: {error:?}"))?;
        let started = match adapter.filter(|adapter| matches_provider(stream, adapter)) {
            Some(adapter) => stream.speech.begin_pull(adapter, input, stopped),
            None => Err(EspeakFailure::StaleProvider),
        };
        match started {
            Ok(()) => stream.pending = Some((request, maximum)),
            Err(error) => {
                stream.speech.retire();
                complete_pcm(
                    &mut self.scheduler,
                    request,
                    maximum,
                    Err(error.host_failure()),
                )?;
            }
        }
        Ok(true)
    }

    pub(crate) fn poll_speech_pull(
        &mut self,
        adapter: Option<&EspeakSpeechAdapter>,
        stopped: impl Fn() -> bool,
    ) -> Result<bool, String> {
        for stream in &mut self.speech_streams {
            let Some((request, maximum)) = stream.pending else {
                continue;
            };
            let result = match adapter.filter(|adapter| matches_provider(stream, adapter)) {
                Some(adapter) => stream.speech.poll_pcm(adapter, &stopped),
                None => Err(EspeakFailure::StaleProvider),
            };
            match result {
                Ok(Poll::Pending) => continue,
                Ok(Poll::Ready(pcm)) => {
                    complete_pcm(&mut self.scheduler, request, maximum, Ok(pcm))?;
                }
                Err(error) => {
                    stream.speech.retire();
                    complete_pcm(
                        &mut self.scheduler,
                        request,
                        maximum,
                        Err(error.host_failure()),
                    )?;
                }
            }
            stream.pending = None;
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn cancel_speech_pull(
        &mut self,
        cancel: HostCallCancellation,
    ) -> Result<bool, String> {
        let pending = self.speech_streams.iter_mut().find_map(|stream| {
            stream
                .pending
                .filter(|(request, _)| {
                    request.node == cancel.node
                        && request.call == cancel.call
                        && request.request == cancel.request
                })
                .map(|pending| (stream, pending))
        });
        let Some((stream, (request, maximum))) = pending else {
            return Ok(false);
        };
        stream.speech.retire();
        complete_pcm(
            &mut self.scheduler,
            request,
            maximum,
            Err(EspeakFailure::Cancelled.host_failure()),
        )?;
        stream.pending = None;
        Ok(true)
    }

    pub(crate) fn retire_speech_streams(&mut self) {
        for stream in &mut self.speech_streams {
            stream.speech.retire();
            stream.pending = None;
        }
    }
}

fn matches_provider(stream: &Stream, adapter: &EspeakSpeechAdapter) -> bool {
    stream.provider.as_slice() == adapter.provider_sha256().as_bytes()
}
