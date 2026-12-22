//! Owned compatibility descriptions and borrowed views of admitted Host work.
use super::InstalledRemoteFragment;
use conduit_core::HostCallContractId;
use conduit_kernel::{
    scheduler::{HostCallCancellation, HostCallRequest},
    HostCallOutcome,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteHostWork {
    pub request: HostCallRequest,
    pub contract_id: HostCallContractId,
    pub maximum_output_bytes: u32,
    pub input: Vec<u8>,
}

/// An immutable view into the prepared contract and retained kernel input.
/// The runtime cannot advance or complete the request while this borrow is live.
#[derive(Clone, Copy, Debug)]
pub struct RemoteHostWorkRef<'a> {
    pub request: HostCallRequest,
    pub contract_id: &'a HostCallContractId,
    pub maximum_output_bytes: u32,
    pub input: &'a [u8],
}

impl InstalledRemoteFragment {
    pub(in crate::installed_std) fn model_scheduler(&mut self) -> &mut super::InstalledScheduler {
        &mut self.scheduler
    }

    pub fn next_host_request(&mut self) -> Option<HostCallRequest> {
        self.scheduler.next_host_request()
    }
    pub(crate) fn next_member_host_cancellation(&mut self) -> Option<HostCallCancellation> {
        self.scheduler.next_host_cancellation()
    }

    pub fn complete_host_call(
        &mut self,
        request: HostCallRequest,
        outcome: HostCallOutcome,
    ) -> Result<(), String> {
        self.scheduler
            .complete_host_call(request.node, request.request, outcome)
            .map_err(|error| format!("complete remote std host-call: {error:?}"))
    }

    pub fn host_request_view(
        &self,
        request: HostCallRequest,
    ) -> Result<RemoteHostWorkRef<'_>, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|operation| operation.node == request.node && operation.call == request.call)
            .ok_or_else(|| "remote host request has no lowered contract identity".to_string())?;
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote std host input: {error:?}"))?;
        Ok(RemoteHostWorkRef {
            request,
            contract_id: &operation.contract_id,
            maximum_output_bytes: operation.binding.maximum_output_bytes,
            input,
        })
    }

    /// Keep the owned API for callers that need to retain a description.
    pub fn describe_host_request(
        &self,
        request: HostCallRequest,
    ) -> Result<RemoteHostWork, String> {
        let view = self.host_request_view(request)?;
        Ok(RemoteHostWork {
            request: view.request,
            contract_id: view.contract_id.clone(),
            maximum_output_bytes: view.maximum_output_bytes,
            input: view.input.to_vec(),
        })
    }
}

use super::super::model_work_pending::MemberInference;
use crate::hosted_model_work::HostedModelWorkAdapter;

impl InstalledRemoteFragment {
    pub(crate) fn attach_member_inference(
        &mut self,
        fragment: &conduit_core::PlanFragment,
        adapter: &mut Option<Box<dyn HostedModelWorkAdapter>>,
    ) -> Result<(), String> {
        if self.inference.is_some() || fragment.fragment_id != self.lowered.identity.fragment_id {
            return Err("member model preparation requires its original fragment".into());
        }
        self.inference = MemberInference::prepare(fragment, adapter)?.map(Box::new);
        Ok(())
    }

    pub(crate) fn release_member_inference(
        &mut self,
        adapter: &mut Option<Box<dyn HostedModelWorkAdapter>>,
    ) {
        if let Some(work) = self.inference.take() {
            *adapter = work.release();
        }
    }
    pub(crate) fn cancel_member_inference(&mut self, cancellation: HostCallCancellation) -> bool {
        self.inference
            .as_mut()
            .is_some_and(|work| work.cancel(cancellation))
    }
    pub(crate) fn begin_member_inference(
        &mut self,
        request: HostCallRequest,
        control: &crate::RunControl,
    ) -> Result<bool, String> {
        let Some(mut work) = self.inference.take() else {
            return Ok(false);
        };
        let result = work.begin(self, request, control);
        self.inference = Some(work);
        result
    }
    pub(crate) fn poll_member_inference(
        &mut self,
        control: &crate::RunControl,
    ) -> Result<bool, String> {
        let Some(mut work) = self.inference.take() else {
            return Ok(false);
        };
        let result = work.poll(self, control);
        self.inference = Some(work);
        result
    }
}
