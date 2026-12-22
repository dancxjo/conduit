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
}
pub(super) struct InstalledLocalModelHost<'a> {
    adapter: Option<&'a mut (dyn HostedLocalModelAdapter + 'static)>,
    pending: Option<Pending>,
    stream_active: bool,
    reply: u64,
    reply_completion_pending: bool,
    reply_events: usize,
    play: String,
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
            pending: None,
            stream_active: false,
            reply: 0,
            reply_completion_pending: false,
            reply_events: 0,
            play: play.into(),
        })
    }
    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn completed_replies(&self) -> u64 {
        self.reply
    }

    fn poll_stream(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> Result<Option<ModelHostCompletion>, String> {
        output.clear();
        super::local_model_back::validate(placement)?;
        let Some(adapter) = self.adapter.as_deref_mut() else {
            return Ok(Some(ModelHostCompletion::Refused));
        };
        if !self.stream_active
            && !adapter
                .offer()
                .capability_offers()
                .map_err(|error| format!("active stream offer: {error:?}"))?
                .iter()
                .any(|offer| {
                    offer.kind_id == placement.kind_id
                        && offer.implementation.artifact_id == placement.artifact_id
                })
        {
            return Ok(Some(ModelHostCompletion::Refused));
        }
        let step = adapter.poll_stream_step(placement, input);
        self.stream_active = !matches!(
            step,
            Some(crate::hosted_local_model::LocalModelStreamStep::Terminal(_))
        );
        Ok(step.map(|step| model_host::stream_completion(step, output)))
    }
    pub(super) fn execute(
        &mut self,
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
        if placement.kind_id.as_str() == conduit_ai::LLM_STREAM_REPLIES_KIND {
            if self.reply_completion_pending {
                self.reply_completion_pending = false;
                self.reply += 1;
                return Ok(Some(ModelHostCompletion::StreamComplete));
            }
            self.pending = Some(Pending {
                request,
                maximum_output_bytes,
                input_bytes: input.len(),
            });
            return Ok(None);
        }
        if placement.kind_id.as_str() != conduit_ai::LLM_GENERATE_FLOW_KIND {
            return model_host::execute(
                conduit_ai::LOCAL_MODEL_OPERATION,
                placement,
                input,
                (&self.play, request.request),
                self.adapter.as_deref_mut(),
                output,
            )
            .map(Some);
        }
        super::local_model_back::validate(placement)?;
        let Some(adapter) = self.adapter.as_deref_mut() else {
            return Ok(Some(ModelHostCompletion::Refused));
        };
        if !adapter
            .offer()
            .capability_offers()
            .map_err(|e| format!("generation offer: {e:?}"))?
            .iter()
            .any(|offer| {
                offer.kind_id == placement.kind_id
                    && offer.implementation.artifact_id == placement.artifact_id
            })
        {
            return Ok(Some(ModelHostCompletion::Refused));
        }
        match adapter.begin_generation(placement, input, output) {
            Some(terminal) => model_host::finish_terminal(
                terminal,
                placement,
                (&self.play, request.request),
                input.len(),
                output,
            )
            .map(Some),
            None => {
                output.clear();
                self.pending = Some(Pending {
                    request,
                    maximum_output_bytes,
                    input_bytes: input.len(),
                });
                Ok(None)
            }
        }
    }
    pub(super) fn poll(
        &mut self,
        scheduler: &mut InstalledScheduler,
        placements: &[PlannedGear],
        output: &mut Vec<u8>,
        stopped: impl Fn() -> bool,
    ) -> Result<(), String> {
        self.poll_with_placement(
            scheduler,
            |node| placements.get(usize::from(node.0)),
            output,
            stopped,
        )
    }

    pub(super) fn poll_with_placement<'p>(
        &mut self,
        scheduler: &mut InstalledScheduler,
        placement: impl FnOnce(conduit_kernel::NodeId) -> Option<&'p PlannedGear>,
        output: &mut Vec<u8>,
        stopped: impl Fn() -> bool,
    ) -> Result<(), String> {
        let Some(pending) = self.pending else {
            return Ok(());
        };
        if stopped() {
            return Ok(());
        }
        output.clear();
        let placement =
            placement(pending.request.node).ok_or("pending generation placement missing")?;
        let completion = if placement.kind_id.as_str() == conduit_ai::LLM_STREAM_REPLIES_KIND {
            let input = scheduler
                .host_value(pending.request.input.value)
                .map_err(|error| format!("read pending reply input: {error:?}"))?;
            self.poll_reply(placement, input, output)?
        } else if let Some(terminal) = self
            .adapter
            .as_deref_mut()
            .and_then(|a| a.poll_generation(output))
        {
            Some(model_host::finish_terminal(
                terminal,
                placement,
                (&self.play, pending.request.request),
                pending.input_bytes,
                output,
            )?)
        } else {
            None
        };
        let Some(completion) = completion else {
            return Ok(());
        };
        if stopped() {
            output.clear();
            return Ok(());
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
        Ok(())
    }

    fn poll_reply(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> Result<Option<ModelHostCompletion>, String> {
        use conduit_ai::GeneratedReplyEvent;
        if self.reply_events == conduit_ai::MAXIMUM_GENERATED_REPLY_EVENTS {
            self.cancel_stream();
            return Ok(Some(ModelHostCompletion::ResponseBoundExceeded));
        }
        let Some(completion) = self.poll_stream(placement, input, output)? else {
            return Ok(None);
        };
        let event = match completion {
            ModelHostCompletion::Output => GeneratedReplyEvent::Delta {
                reply: self.reply,
                chunk: conduit_ai::decode_generated_text_chunk(output)
                    .map_err(|error| format!("decode local model reply chunk: {error:?}"))?,
            },
            ModelHostCompletion::StreamComplete => {
                self.reply_completion_pending = true;
                GeneratedReplyEvent::Completed { reply: self.reply }
            }
            other => return Ok(Some(other)),
        };
        let encoded = event
            .encode()
            .map_err(|error| format!("encode reply event: {error:?}"))?;
        output.clear();
        output.extend_from_slice(&encoded);
        self.reply_events += 1;
        Ok(Some(ModelHostCompletion::Output))
    }
    pub(super) fn cancel(&mut self, cancelled: HostCallCancellation) {
        if self.pending.is_some_and(|pending| {
            pending.request.node == cancelled.node && pending.request.request == cancelled.request
        }) {
            self.cancel_all();
        }
    }
    pub(super) fn cancel_all(&mut self) {
        if self.pending.take().is_some() {
            if let Some(adapter) = self.adapter.as_deref_mut() {
                adapter.cancel_generation();
            }
        }
        self.cancel_stream();
    }

    fn cancel_stream(&mut self) {
        if std::mem::take(&mut self.stream_active) {
            if let Some(adapter) = self.adapter.as_deref_mut() {
                adapter.cancel_stream();
            }
        }
    }
}
impl Drop for InstalledLocalModelHost<'_> {
    fn drop(&mut self) {
        self.cancel_all();
    }
}
