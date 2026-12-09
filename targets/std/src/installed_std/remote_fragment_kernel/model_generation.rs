//! Background generation for an admitted member's model Flow.
use super::*;
use crate::hosted_local_model::HostedLocalModelAdapter;
use conduit_kernel::scheduler::HostCallCancellation;

impl InstalledRemoteFragment {
    pub(crate) fn prepare_background_generation(
        &self,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
    ) -> Result<(), String> {
        if self.has_background_generation() {
            adapter
                .ok_or("background generation requires an initialized model adapter")?
                .prepare_shared_background_generation(
                    self.placements
                        .as_ref()
                        .ok_or("background generation lost its placement table")?,
                )?;
        }
        Ok(())
    }

    pub(crate) fn prepare_funded_background_generation(
        &self,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
        _ledger: &crate::kernel_preparation::KernelResourceLedger,
        _placement_lease: &crate::kernel_preparation::ImageMemoryLease,
    ) -> Result<(), String> {
        if !self.has_background_generation() {
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        {
            adapter
                .and_then(|adapter| adapter.selected_ollama())
                .ok_or("selected IMAGE generation requires an initialized Ollama adapter")?
                .prepare_funded_shared_worker(
                    self.placements
                        .as_ref()
                        .ok_or("generation lost its placement table")?,
                    _ledger,
                    _placement_lease,
                )
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = adapter;
            Err("selected IMAGE generation requires qualified Linux backing".into())
        }
    }

    pub(crate) fn release_background_generation(
        &mut self,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
    ) -> Result<(), String> {
        let background = self.has_background_generation();
        let streaming = self.has_reply_event_generation();
        if background || streaming {
            let adapter = adapter.ok_or("generation lost its selected model adapter")?;
            if background {
                adapter.release_shared_background_generation(
                    self.placements
                        .as_ref()
                        .ok_or("generation lost its placement table")?,
                    self.model_generation.is_pending(),
                )?;
            }
            if streaming {
                adapter.cancel_stream();
            }
            self.model_generation.cancel_all(None);
        }
        Ok(())
    }

    pub(crate) fn cancel_background_generation(
        &mut self,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
    ) {
        let streaming = self.has_reply_event_generation();
        if let Some(adapter) = adapter {
            self.model_generation.cancel_all(Some(&mut *adapter));
            if streaming {
                adapter.cancel_stream();
            }
        } else {
            self.model_generation.cancel_all(None);
        }
    }

    fn has_reply_event_generation(&self) -> bool {
        self.placements.as_deref().is_some_and(|placements| {
            placements
                .iter()
                .any(|gear| gear.kind_id.as_str() == conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND)
        })
    }

    pub(crate) fn cancel_model_request(
        &mut self,
        cancellation: HostCallCancellation,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
    ) -> Result<bool, String> {
        if !self.model_generation.matches(cancellation) {
            return Ok(false);
        }
        self.cancel_background_generation(adapter);
        self.scheduler
            .complete_host_call(
                cancellation.node,
                cancellation.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Cancelled,
                    output: None,
                    failure: None,
                },
            )
            .map_err(|error| format!("complete background generation cancellation: {error:?}"))?;
        Ok(true)
    }

    pub(crate) fn poll_background_generation(
        &mut self,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
        stopped: impl Fn() -> bool,
    ) -> Result<bool, String> {
        if !self.model_generation.is_pending() {
            return Ok(false);
        }
        let play = self
            .provider_play_id
            .as_ref()
            .ok_or("background generation has no exact Play identity")?;
        if adapter.is_none() {
            return Err("pending generation lost its selected model adapter".into());
        }
        self.model_generation.poll(
            adapter,
            play.as_str(),
            &mut self.scheduler,
            self.placements.as_deref().map_or(&[], Vec::as_slice),
            &mut self.model_output_buffer,
            stopped,
        )
    }

    pub(crate) fn begin_background_generation(
        &mut self,
        request: HostCallRequest,
        adapter: Option<&mut (dyn HostedLocalModelAdapter + 'static)>,
    ) -> Result<bool, String> {
        let work = self.host_request_view(request)?;
        if work.contract_id.as_str() != conduit_ai::LOCAL_MODEL_OPERATION {
            return Ok(false);
        }
        let placement = self
            .placements
            .as_deref()
            .and_then(|placements| placements.get(usize::from(request.node.0)))
            .ok_or("generation has no exact placement")?;
        if !matches!(
            placement.kind_id.as_str(),
            conduit_ai::LLM_GENERATE_FLOW_KIND | conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND
        ) {
            return Ok(false);
        }
        if !self.scheduler.host_call_is_pending(request) {
            return Err("generation is outside its dispatched Host Call".into());
        }
        let play = self
            .provider_play_id
            .as_ref()
            .ok_or("generation has no exact Play identity")?;
        let maximum = work.maximum_output_bytes;
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read generation input: {error:?}"))?;
        let completion = self.model_generation.execute(
            adapter,
            play.as_str(),
            request,
            maximum,
            placement,
            input,
            &mut self.model_output_buffer,
        )?;
        if let Some(completion) = completion {
            let output = if completion.has_output() {
                let value = self
                    .scheduler
                    .store_host_value(&self.model_output_buffer)
                    .map_err(|error| format!("store generation output: {error:?}"))?;
                Some(
                    BoundedValueRef::new(value, maximum)
                        .map_err(|error| format!("bound generation output: {error:?}"))?,
                )
            } else {
                None
            };
            self.complete_host_call(request, completion.outcome(output))?;
        }
        Ok(true)
    }

    fn has_background_generation(&self) -> bool {
        self.provider_placements()
            .iter()
            .any(|gear| gear.kind_id.as_str() == conduit_ai::LLM_GENERATE_FLOW_KIND)
    }
}
