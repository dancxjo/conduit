//! Selected single-clip Whisper operation on the reference hosted Body path.
use super::*;
use crate::hosted_speech_recognition::{PendingRecognition, WhisperFailure, WhisperSpeechAdapter};
use crate::installed_std::{whisper_language, whisper_speech_back};
use conduit_kernel::NodeId;
use conduit_std_offers::{
    WHISPER_CLIP_SPEECH_IMPLEMENTATION, WHISPER_CLIP_SPEECH_OPERATION,
    WHISPER_WINDOWS_IMPLEMENTATION, WHISPER_WINDOWS_OPERATION,
};

pub(super) struct Session<'a> {
    node: NodeId,
    language: whisper_language::PreparedWhisperLanguage,
    adapter: &'a mut WhisperSpeechAdapter,
    pending: Option<(HostCallRequest, PendingRecognition)>,
    events: bool,
}

pub(super) fn supports(operation: &LoweredHostCall) -> bool {
    let (target, limit) = match operation.contract_id.as_str() {
        WHISPER_CLIP_SPEECH_OPERATION => (
            conduit_tongues::SPEECH_RECOGNITION_RESULT_KIND,
            conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES,
        ),
        WHISPER_WINDOWS_OPERATION => (
            conduit_tongues::RECOGNITION_EVENT_VALUE_KIND,
            conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES,
        ),
        _ => return false,
    };
    operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == target)
        && operation.binding.maximum_input_bytes == conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32
        && operation.binding.maximum_output_bytes == limit as u32
}

impl<'a> BodyKernel<'a> {
    pub(crate) fn prepare_whisper_clip(
        &mut self,
        plots: &[BodyPlotPlan],
        adapter: Option<&'a mut WhisperSpeechAdapter>,
    ) -> Result<(), String> {
        let mut placements = plots
            .iter()
            .flat_map(|plot| &plot.plan.fragments)
            .flat_map(|fragment| fragment.placements.iter().map(move |gear| (fragment, gear)))
            .filter(|(_, gear)| {
                matches!(
                    gear.implementation_id.as_str(),
                    WHISPER_CLIP_SPEECH_IMPLEMENTATION | WHISPER_WINDOWS_IMPLEMENTATION
                )
            });
        let Some((fragment, gear)) = placements.next() else {
            return Ok(());
        };
        if placements.next().is_some() {
            return Err("Body Whisper clip recognition requires one selected process".into());
        }
        let adapter = adapter.ok_or("Body Whisper clip recognition has no installed provider")?;
        let node = self
            .partitions
            .iter()
            .find(|part| {
                part.plan_id == fragment.plan_id && part.fragment_id == fragment.fragment_id
            })
            .and_then(|part| part.node_for_placement(&gear.placement_id))
            .ok_or("Body Whisper clip placement was not lowered")?;
        let language = whisper_language::PreparedWhisperLanguage::prepare(gear)?;
        language
            .validate_provider(adapter)
            .map_err(|error| error.to_string())?;
        self.whisper_clip = Some(Session {
            node,
            language,
            adapter,
            pending: None,
            events: gear.implementation_id.as_str() == WHISPER_WINDOWS_IMPLEMENTATION,
        });
        Ok(())
    }
}

pub(super) fn begin(
    operation: &LoweredHostCall,
    request: HostCallRequest,
    scheduler: &mut InstalledScheduler,
    session: Option<&mut Session<'_>>,
    mut cancelled: impl FnMut() -> bool,
) -> Result<(), String> {
    let session = session.ok_or("Body Whisper clip has no prepared provider")?;
    if session.node != request.node
        || operation.node != request.node
        || operation.call != request.call
        || request.input.admitted_bytes != operation.binding.maximum_input_bytes
        || !matches!(
            scheduler.drivers().get(usize::from(request.node.0)),
            Some(InstalledBack::WhisperSpeech(_))
        )
    {
        return Err("Body Whisper clip request differs from its planned operation".into());
    }
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("Body Whisper clip input: {error:?}"))?;
    if session.pending.is_some() {
        return Err("Body Whisper already has an admitted in-flight request".into());
    }
    match session
        .adapter
        .begin_clip(input, session.language.request(), &mut cancelled)
    {
        Ok(pending) => {
            session.pending = Some((request, pending));
            Ok(())
        }
        Err(_) if cancelled() => Ok(()),
        Err(error) => complete(
            scheduler,
            request,
            operation.binding.maximum_output_bytes,
            Err(error),
        ),
    }
}

impl Session<'_> {
    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn cancel(
        &mut self,
        cancellation: conduit_kernel::scheduler::HostCallCancellation,
    ) -> Result<(), String> {
        if let Some((request, _)) = &self.pending {
            if request.node != cancellation.node
                || request.request != cancellation.request
                || request.call != cancellation.call
            {
                return Err("Body Whisper cancellation has a different request identity".into());
            }
        }
        self.pending.take();
        Ok(())
    }

    pub(super) fn poll(
        &mut self,
        scheduler: &mut InstalledScheduler,
        cancelled: impl Fn() -> bool,
    ) -> Result<(), String> {
        let Some((request, operation)) = self.pending.as_mut() else {
            return Ok(());
        };
        if cancelled() {
            return Ok(());
        }
        let result = match self.adapter.poll_recognition(operation, false) {
            Ok(None) => return Ok(()),
            Ok(Some(bytes)) if self.events => {
                conduit_tongues::recognition_result_to_window_event(&bytes)
                    .map_err(|_| WhisperFailure::OutputOverflow)
            }
            Ok(Some(bytes)) => Ok(Some(bytes)),
            Err(error) => Err(error),
        };
        if cancelled() {
            return Ok(());
        }
        let request = *request;
        self.pending.take();
        complete(
            scheduler,
            request,
            if self.events {
                conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32
            } else {
                conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32
            },
            result,
        )
    }
}

fn complete(
    scheduler: &mut InstalledScheduler,
    request: HostCallRequest,
    maximum_output_bytes: u32,
    result: Result<Option<Vec<u8>>, WhisperFailure>,
) -> Result<(), String> {
    let outcome = match result {
        Ok(Some(encoded)) => {
            let value = scheduler
                .store_host_value(&encoded)
                .map_err(|error| format!("Body Whisper clip result: {error:?}"))?;
            let output = BoundedValueRef::new(value, maximum_output_bytes)
                .map_err(|error| format!("Body Whisper clip result bound: {error:?}"))?;
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(output),
                failure: None,
            }
        }
        Ok(None) => HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: None,
            failure: None,
        },
        Err(error) => whisper_speech_back::failure_outcome(error),
    };
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("complete Body Whisper clip operation: {error:?}"))
}
