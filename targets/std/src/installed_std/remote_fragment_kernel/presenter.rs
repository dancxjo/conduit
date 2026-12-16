//! One prepared Presenter operation on its original remote member fragment.
use super::super::model_host::{self, ModelHostCompletion};
use super::InstalledRemoteFragment;
use crate::hosted_local_model::{HostedLocalModelAdapter, LocalModelAdapterTerminal};
use conduit_core::{PlanFragment, PlannedGear};
use conduit_kernel::{
    scheduler::{HostCallCancellation, HostCallRequest},
    BoundedValueRef,
};

type Adapter = dyn HostedLocalModelAdapter + 'static;

#[derive(Default)]
pub(super) struct Presenter {
    prepared: bool,
    pending: Option<Pending>,
}

#[derive(Clone, Copy)]
struct Pending {
    request: HostCallRequest,
    input_bytes: usize,
    maximum: u32,
}

fn placements(fragment: &PlanFragment) -> impl Iterator<Item = &PlannedGear> {
    fragment
        .placements
        .iter()
        .filter(|placement| placement.kind_id.as_str() == conduit_ai::LLM_PRESENT_KIND)
}

impl InstalledRemoteFragment {
    pub(crate) fn presenter_backing_bytes(fragment: &PlanFragment) -> Result<usize, String> {
        let mut selected = placements(fragment);
        let Some(placement) = selected.next() else {
            return Ok(0);
        };
        if selected.next().is_some() {
            return Err("remote member admits one Presenter worker per fragment".into());
        }
        let [call] = placement.host_calls.as_slice() else {
            return Err("selected Presenter requires one exact Host Call".into());
        };
        let table = serde_json::to_vec(placement)
            .map_err(|error| format!("size selected Presenter placement: {error}"))?;
        crate::hosted_local_model::PREPARED_MODEL_WORKER_STACK_BYTES
            .checked_add(call.maximum_input_bytes as usize)
            .and_then(|bytes| bytes.checked_add(2 * call.maximum_output_bytes as usize))
            .and_then(|bytes| bytes.checked_add(2 * table.len()))
            .ok_or_else(|| "remote Presenter backing overflow".into())
    }

    pub(crate) fn prepare_presenter(
        &mut self,
        fragment: &PlanFragment,
        adapter: Option<&mut Adapter>,
    ) -> Result<(), String> {
        let Some(placement) = placements(fragment).next() else {
            return Ok(());
        };
        let adapter = adapter.ok_or("selected remote Presenter has no installed model")?;
        adapter.prepare_background_generation(core::slice::from_ref(placement))?;
        self.presenter.prepared = true;
        Ok(())
    }

    pub(crate) fn begin_presenter_call(
        &mut self,
        request: HostCallRequest,
        adapter: Option<&mut Adapter>,
    ) -> Result<bool, String> {
        if !self.presenter.prepared {
            return Ok(false);
        }
        let Some(placement) = self
            .placements
            .get(usize::from(request.node.0))
            .filter(|placement| placement.kind_id.as_str() == conduit_ai::LLM_PRESENT_KIND)
        else {
            return Ok(false);
        };
        let work = self.host_request_view(request)?;
        if work.contract_id.as_str() != conduit_ai::LOCAL_MODEL_OPERATION
            || self.presenter.pending.is_some()
        {
            return Err("remote Presenter request differs from its selected operation".into());
        }
        super::super::local_model_back::validate(placement)?;
        let pending = Pending {
            request,
            input_bytes: work.input.len(),
            maximum: work.maximum_output_bytes,
        };
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote Presenter input: {error:?}"))?;
        let terminal = if let Some(adapter) = adapter {
            adapter.begin_generation(placement, input, &mut self.model_output_buffer)
        } else {
            Some(LocalModelAdapterTerminal::ProviderLost)
        };
        if let Some(terminal) = terminal {
            self.finish_presenter(pending, terminal)?;
        } else {
            self.presenter.pending = Some(pending);
        }
        Ok(true)
    }

    pub(crate) fn poll_presenter_call(
        &mut self,
        adapter: Option<&mut Adapter>,
    ) -> Result<bool, String> {
        let Some(pending) = self.presenter.pending else {
            return Ok(false);
        };
        let terminal = if let Some(adapter) = adapter {
            adapter.poll_generation(&mut self.model_output_buffer)
        } else {
            Some(LocalModelAdapterTerminal::ProviderLost)
        };
        let Some(terminal) = terminal else {
            return Ok(false);
        };
        self.finish_presenter(pending, terminal)?;
        self.presenter.pending = None;
        Ok(true)
    }

    pub(crate) fn cancel_presenter_call(
        &mut self,
        cancellation: HostCallCancellation,
        adapter: Option<&mut Adapter>,
    ) -> Result<bool, String> {
        let Some(pending) = self.presenter.pending.filter(|pending| {
            pending.request.node == cancellation.node
                && pending.request.request == cancellation.request
                && pending.request.call == cancellation.call
        }) else {
            return Ok(false);
        };
        if let Some(adapter) = adapter {
            adapter.cancel_generation();
        }
        self.model_output_buffer.clear();
        self.finish_presenter(pending, LocalModelAdapterTerminal::Cancelled)?;
        self.presenter.pending = None;
        Ok(true)
    }

    pub(crate) fn stop_presenter(&mut self, adapter: Option<&mut Adapter>) {
        if self.presenter.prepared {
            if let Some(adapter) = adapter {
                adapter.cancel_generation();
            }
            self.presenter.pending = None;
        }
    }

    pub(crate) fn retire_presenter(&mut self, adapter: Option<&mut Adapter>) -> Result<(), String> {
        if self.presenter.prepared {
            if let Some(adapter) = adapter {
                adapter.prepare_background_generation(&[])?;
            }
            self.presenter = Presenter::default();
        }
        Ok(())
    }

    fn finish_presenter(
        &mut self,
        pending: Pending,
        terminal: LocalModelAdapterTerminal,
    ) -> Result<(), String> {
        let placement = self
            .placements
            .get(usize::from(pending.request.node.0))
            .ok_or("pending Presenter lost the selected placement")?;
        let play = self
            .provider_play_id
            .as_ref()
            .ok_or("pending Presenter lost its Play")?;
        let mut completion = model_host::finish_terminal(
            terminal,
            placement,
            (play.as_str(), pending.request.request),
            pending.input_bytes,
            &mut self.model_output_buffer,
        )?;
        let output = if !completion.has_output() {
            None
        } else if self.model_output_buffer.len() > pending.maximum as usize {
            completion = ModelHostCompletion::ResponseBoundExceeded;
            None
        } else {
            let value = self
                .scheduler
                .store_host_value(&self.model_output_buffer)
                .map_err(|error| format!("store remote Presenter output: {error:?}"))?;
            Some(
                BoundedValueRef::new(value, pending.maximum)
                    .map_err(|error| format!("bound remote Presenter output: {error:?}"))?,
            )
        };
        self.complete_host_call(pending.request, completion.outcome(output))
    }
}
