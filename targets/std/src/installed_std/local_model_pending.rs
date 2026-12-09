//! One pending generation belongs to one existing kernel Host Call.
use super::{
    model_host::{self, ModelHostCompletion},
    InstalledScheduler,
};
use crate::hosted_local_model::HostedLocalModelAdapter;
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{HostCallCancellation, HostCallRequest},
    BoundedValueRef,
};

#[derive(Clone, Copy)]
struct Pending {
    request: HostCallRequest,
    maximum_output_bytes: u32,
    input_bytes: usize,
    streaming: bool,
}
#[derive(Default)]
pub(super) struct PendingGeneration {
    pending: Option<Pending>,
}

pub(super) struct InstalledLocalModelHost<'a> {
    adapter: Option<&'a mut (dyn HostedLocalModelAdapter + 'static)>,
    generation: PendingGeneration,
    play: String,
    streaming: bool,
}

impl<'a> InstalledLocalModelHost<'a> {
    pub(super) fn prepare(
        mut adapter: Option<&'a mut (dyn HostedLocalModelAdapter + 'static)>,
        placements: &[PlannedGear],
        play: &str,
    ) -> Result<Self, String> {
        if let Some(adapter) = adapter.as_deref_mut() {
            adapter.prepare_background_generation(placements)?;
        }
        Ok(Self {
            adapter,
            generation: PendingGeneration::default(),
            play: play.into(),
            streaming: placements.iter().any(|placement| {
                placement.kind_id.as_str() == conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND
            }),
        })
    }

    pub(super) fn is_pending(&self) -> bool {
        self.generation.is_pending()
    }

    pub(super) fn execute(
        &mut self,
        request: HostCallRequest,
        maximum_output_bytes: u32,
        placement: &PlannedGear,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> Result<Option<ModelHostCompletion>, String> {
        self.generation.execute(
            self.adapter.as_deref_mut(),
            &self.play,
            request,
            maximum_output_bytes,
            placement,
            input,
            output,
        )
    }

    pub(super) fn poll(
        &mut self,
        scheduler: &mut InstalledScheduler,
        placements: &[PlannedGear],
        output: &mut Vec<u8>,
        stopped: impl Fn() -> bool,
    ) -> Result<(), String> {
        self.generation
            .poll(
                self.adapter.as_deref_mut(),
                &self.play,
                scheduler,
                placements,
                output,
                stopped,
            )
            .map(|_| ())
    }

    pub(super) fn cancel(&mut self, cancelled: HostCallCancellation) {
        if self.generation.matches(cancelled) {
            self.cancel_all();
        }
    }

    pub(super) fn cancel_all(&mut self) {
        self.generation.cancel_all(self.adapter.as_deref_mut());
        if self.streaming {
            if let Some(adapter) = self.adapter.as_deref_mut() {
                adapter.cancel_stream();
            }
        }
    }
}

impl PendingGeneration {
    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn execute(
        &mut self,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
        play: &str,
        request: HostCallRequest,
        maximum_output_bytes: u32,
        placement: &PlannedGear,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> Result<Option<ModelHostCompletion>, String> {
        output.clear();
        if self.pending.is_some() {
            return Ok(Some(ModelHostCompletion::Refused));
        }
        let kind = placement.kind_id.as_str();
        let streaming = kind == conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND;
        if !streaming && kind != conduit_ai::LLM_GENERATE_FLOW_KIND {
            return model_host::execute(
                conduit_ai::LOCAL_MODEL_OPERATION,
                placement,
                input,
                (play, request.request),
                adapter,
                output,
            )
            .map(Some);
        }
        super::local_model_back::validate(placement)?;
        let Some(adapter) = adapter else {
            return Ok(Some(ModelHostCompletion::Refused));
        };
        if !adapter
            .offer()
            .offers_artifact(placement.kind_id.as_str(), placement.artifact_id.as_str())
            .map_err(|e| format!("generation offer: {e:?}"))?
        {
            return Ok(Some(ModelHostCompletion::Refused));
        }
        let completion = if streaming {
            adapter
                .begin_stream_step(placement, input)
                .map(|step| model_host::finish_stream_step(step, output))
        } else {
            adapter
                .begin_generation(placement, input, output)
                .map(|terminal| {
                    model_host::finish_terminal(
                        terminal,
                        placement,
                        (play, request.request),
                        input.len(),
                        output,
                    )
                })
                .transpose()?
        };
        if completion.is_none() {
            output.clear();
            self.pending = Some(Pending {
                request,
                maximum_output_bytes,
                input_bytes: input.len(),
                streaming,
            });
        }
        Ok(completion)
    }
    pub(super) fn poll(
        &mut self,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
        play: &str,
        scheduler: &mut InstalledScheduler,
        placements: &[PlannedGear],
        output: &mut Vec<u8>,
        stopped: impl Fn() -> bool,
    ) -> Result<bool, String> {
        let Some(pending) = self.pending else {
            return Ok(false);
        };
        if stopped() {
            return Ok(false);
        }
        output.clear();
        let Some(adapter) = adapter else {
            return Ok(false);
        };
        let completion = if pending.streaming {
            adapter
                .poll_stream_step()
                .map(|step| model_host::finish_stream_step(step, output))
        } else {
            let placement = placements
                .get(usize::from(pending.request.node.0))
                .ok_or("pending generation placement missing")?;
            adapter
                .poll_generation(output)
                .map(|terminal| {
                    model_host::finish_terminal(
                        terminal,
                        placement,
                        (play, pending.request.request),
                        pending.input_bytes,
                        output,
                    )
                })
                .transpose()?
        };
        let Some(completion) = completion else {
            return Ok(false);
        };
        if stopped() {
            output.clear();
            return Ok(false);
        }
        let completion =
            if completion.has_output() && output.len() > pending.maximum_output_bytes as usize {
                output.clear();
                ModelHostCompletion::InvalidStructuredResult
            } else {
                completion
            };
        let value = if completion.has_output() {
            let value = scheduler
                .store_host_value(output)
                .map_err(|e| format!("store pending generation: {e:?}"))?;
            Some(
                BoundedValueRef::new(value, pending.maximum_output_bytes)
                    .map_err(|e| format!("bound pending generation: {e:?}"))?,
            )
        } else {
            None
        };
        scheduler
            .complete_host_call(
                pending.request.node,
                pending.request.request,
                completion.outcome(value),
            )
            .map_err(|e| format!("complete pending generation: {e:?}"))?;
        self.pending = None;
        Ok(true)
    }
    pub(super) fn matches(&self, cancelled: HostCallCancellation) -> bool {
        self.pending.is_some_and(|pending| {
            pending.request.node == cancelled.node
                && pending.request.call == cancelled.call
                && pending.request.request == cancelled.request
        })
    }

    pub(super) fn cancel_all(
        &mut self,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
    ) {
        if let Some(pending) = self.pending.take() {
            if let Some(adapter) = adapter {
                if pending.streaming {
                    adapter.cancel_stream();
                } else {
                    adapter.cancel_generation();
                }
            }
        }
    }
}

impl Drop for InstalledLocalModelHost<'_> {
    fn drop(&mut self) {
        self.cancel_all();
    }
}
