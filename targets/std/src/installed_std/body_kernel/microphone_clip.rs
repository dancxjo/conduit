//! Exact, explicitly triggered microphone capture in a reference Body Play.
use super::super::microphone_pcm_back::CaptureSchedule;
use super::*;
use crate::hosted_microphone::{AlsaMicrophoneAdapter, MicrophoneFailure, PendingCapture};
use crate::installed_std::microphone_host::{self, pcm::PcmCapture};
use conduit_kernel::NodeId;
use conduit_std_offers::{
    CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION, MICROPHONE_CLIP_IMPLEMENTATION,
    MICROPHONE_CLIP_OPERATION, MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION,
    MICROPHONE_CLIP_SEQUENCE_OPERATION, MICROPHONE_PCM_BLOCK_BYTES, MICROPHONE_PCM_IMPLEMENTATION,
    MICROPHONE_PCM_OPERATION,
};

pub(super) struct Session<'a> {
    node: NodeId,
    implementation: conduit_core::ImplementationId,
    adapter: &'a mut AlsaMicrophoneAdapter,
    pending: Option<(HostCallRequest, PendingCapture)>,
    pcm: Option<PcmCapture>,
    pcm_schedule: Option<CaptureSchedule>,
}

pub(super) fn supports(operation: &LoweredHostCall) -> bool {
    let (target, output_bytes) = match operation.contract_id.as_str() {
        MICROPHONE_CLIP_OPERATION | MICROPHONE_CLIP_SEQUENCE_OPERATION => (
            conduit_audio::AUDIO_PCM_CLIP_INFO_ID,
            conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
        ),
        MICROPHONE_PCM_OPERATION => (conduit_audio::AUDIO_PCM_INFO_ID, MICROPHONE_PCM_BLOCK_BYTES),
        _ => return false,
    };
    operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == target)
        && operation.binding.maximum_input_bytes == 16
        && operation.binding.maximum_output_bytes == output_bytes
}

impl<'a> BodyKernel<'a> {
    pub(crate) fn prepare_microphone_clip(
        &mut self,
        plots: &[BodyPlotPlan],
        adapter: Option<&'a mut AlsaMicrophoneAdapter>,
    ) -> Result<(), String> {
        let mut placements = plots
            .iter()
            .flat_map(|plot| &plot.plan.fragments)
            .flat_map(|fragment| fragment.placements.iter().map(move |gear| (fragment, gear)))
            .filter(|(_, gear)| {
                matches!(
                    gear.implementation_id.as_str(),
                    MICROPHONE_CLIP_IMPLEMENTATION
                        | CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION
                        | MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION
                        | MICROPHONE_PCM_IMPLEMENTATION,
                )
            });
        let Some((fragment, gear)) = placements.next() else {
            return Ok(());
        };
        super::super::microphone_pcm_back::require_live_for_standing_capture(fragment)?;
        if placements.next().is_some() {
            return Err("Body microphone clip requires one selected capture provider".into());
        }
        let adapter = adapter.ok_or("Body capture has no attached microphone provider")?;
        let [resource] = gear.resources.as_slice() else {
            return Err("Body capture requires one selected microphone resource".into());
        };
        let implementation = if matches!(
            gear.implementation_id.as_str(),
            MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION | MICROPHONE_PCM_IMPLEMENTATION
        ) {
            CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION
        } else {
            gear.implementation_id.as_str()
        };
        if implementation != adapter.implementation_id()
            || resource.pool_id != adapter.resource_pool_id()
        {
            return Err("Body capture provider differs from the selected microphone".into());
        }
        let node = self
            .partitions
            .iter()
            .find(|part| {
                part.plan_id == fragment.plan_id && part.fragment_id == fragment.fragment_id
            })
            .and_then(|part| part.node_for_placement(&gear.placement_id))
            .ok_or("Body microphone placement was not lowered")?;
        self.microphone_clip = Some(Session {
            node,
            implementation: implementation.into(),
            adapter,
            pending: None,
            pcm: None,
            pcm_schedule: if gear.implementation_id.as_str() == MICROPHONE_PCM_IMPLEMENTATION {
                Some(CaptureSchedule::from_placement(gear)?)
            } else {
                None
            },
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
    let session = session.ok_or("Body capture lost its selected microphone")?;
    let is_pcm = operation.contract_id.as_str() == MICROPHONE_PCM_OPERATION;
    let input_bound = if is_pcm && request.request.0 > 0 {
        1
    } else {
        operation.binding.maximum_input_bytes
    };
    let back = scheduler.drivers().get(usize::from(request.node.0));
    if session.node != request.node
        || operation.node != request.node
        || operation.call != request.call
        || request.input.admitted_bytes != input_bound
        || !scheduler.host_call_is_pending(request)
        || if is_pcm {
            !matches!(back, Some(InstalledBack::MicrophonePcm(_)))
        } else {
            !matches!(back, Some(InstalledBack::MicrophoneClip(_)))
        }
    {
        return Err("Body microphone request differs from its planned operation".into());
    }
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("Body microphone request input: {error:?}"))?;
    if is_pcm {
        let schedule = session
            .pcm_schedule
            .ok_or("Body microphone PCM schedule is missing")?;
        if request.request.0 != 0 && input != [0] {
            return Err("Body microphone PCM continuation marker is invalid".into());
        }
        if let Some(stream) = session.pcm.as_mut() {
            return stream.resume(request);
        }
        let start = schedule
            .start(request.request)
            .ok_or("Body microphone PCM has no scheduled capture start")?;
        if session.pending.is_some() {
            return Err("Body microphone already has one admitted capture".into());
        }
        if start.window == 0 {
            microphone_host::validate_request(
                input,
                session.implementation.as_str(),
                session.adapter,
            )?;
        }
        return match PcmCapture::begin(request, session.adapter, start, &mut cancelled) {
            Ok(stream) => {
                session.pcm = Some(stream);
                Ok(())
            }
            Err(_) if cancelled() => Ok(()),
            Err(error) => scheduler
                .complete_host_call(
                    request.node,
                    request.request,
                    microphone_host::failure_outcome(error),
                )
                .map_err(|error| format!("complete Body PCM capture startup: {error:?}")),
        };
    }
    microphone_host::validate_request(input, session.implementation.as_str(), session.adapter)?;
    if session.pending.is_some() {
        return Err("Body microphone already has one admitted capture".into());
    }
    match session.adapter.begin_capture(&mut cancelled) {
        Ok(pending) => {
            session.pending = Some((request, pending));
            Ok(())
        }
        Err(_) if cancelled() => Ok(()),
        Err(error) => complete(scheduler, request, Err(error)),
    }
}

impl Session<'_> {
    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some()
            || self
                .pcm
                .as_ref()
                .is_some_and(|capture| capture.pending.is_some())
    }

    pub(super) fn cancel(
        &mut self,
        cancellation: conduit_kernel::scheduler::HostCallCancellation,
    ) -> Result<(), String> {
        if cancellation.node != self.node
            || self.pending.as_ref().is_some_and(|(request, _)| {
                request.request != cancellation.request || request.call != cancellation.call
            })
        {
            return Err("Body microphone cancellation has a different request identity".into());
        }
        self.pending.take();
        self.pcm.take();
        self.adapter.take_receipt();
        Ok(())
    }

    pub(super) fn poll(
        &mut self,
        scheduler: &mut InstalledScheduler,
        cancelled: impl Fn() -> bool,
    ) -> Result<(), String> {
        if let Some(capture) = self.pcm.as_mut() {
            if cancelled() {
                return Ok(());
            }
            if let Some((request, outcome)) = capture.poll(scheduler, false)? {
                if outcome.output.is_none() {
                    self.pcm.take();
                }
                scheduler
                    .complete_host_call(request.node, request.request, outcome)
                    .map_err(|error| format!("complete Body microphone PCM: {error:?}"))?;
            }
            return Ok(());
        }
        let Some((request, pending)) = self.pending.as_mut() else {
            return Ok(());
        };
        if cancelled() {
            return Ok(());
        }
        let result = match self.adapter.poll_capture_clip(
            pending,
            u64::from(request.request.0) + 1,
            &cancelled,
        ) {
            Ok(None) => return Ok(()),
            Ok(Some(clip)) => Ok(clip),
            Err(error) => Err(error),
        };
        if cancelled() {
            return Ok(());
        }
        let request = *request;
        self.pending.take();
        complete(scheduler, request, result)
    }
}

fn complete(
    scheduler: &mut InstalledScheduler,
    request: HostCallRequest,
    result: Result<Vec<u8>, MicrophoneFailure>,
) -> Result<(), String> {
    let outcome = match result {
        Ok(clip) => {
            let value = scheduler
                .store_host_value(&clip)
                .map_err(|error| format!("store Body microphone clip: {error:?}"))?;
            let output = BoundedValueRef::new(value, conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32)
                .map_err(|error| format!("bound Body microphone clip: {error:?}"))?;
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(output),
                failure: None,
            }
        }
        Err(error) => microphone_host::failure_outcome(error),
    };
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("complete Body microphone capture: {error:?}"))
}
