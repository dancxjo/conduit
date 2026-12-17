//! Resident Body route for the selected Current context Host Call.
use super::*;
use crate::installed_std::body_conversation_context_back::BodyConversationContextHost;

impl BodyKernel<'_> {
    pub(in crate::installed_std::body_kernel) fn require_conversation_context(
        &self,
    ) -> Result<(), String> {
        if self.conversation_context.is_none()
            && self.operations.iter().any(|operation| {
                operation.contract_id.as_str()
                    == conduit_std_offers::BODY_CONVERSATION_CONTEXT_OPERATION
            })
        {
            return Err("Body context has no admitted source for this Play".into());
        }
        Ok(())
    }

    pub(crate) fn bind_conversation_context(
        &mut self,
        source: Option<&crate::BodyConversationContextSource>,
    ) -> Result<(), String> {
        let mut calls = self.operations.iter().filter(|call| {
            call.contract_id.as_str() == conduit_std_offers::BODY_CONVERSATION_CONTEXT_OPERATION
        });
        if calls.next().is_none() {
            return Ok(());
        }
        if calls.next().is_some() {
            return Err("resident kernel supports one selected Body context source".into());
        }
        let source = source.ok_or("resident Body context has no admitted owner source")?;
        self.conversation_context = Some(BodyConversationContextHost::new(Some(source)));
        Ok(())
    }

    pub(in crate::installed_std::body_kernel) fn accept_conversation_context(
        &mut self,
        request: HostCallRequest,
    ) -> Result<(), String> {
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("resident Body context request value: {error:?}"))?;
        self.conversation_context
            .as_mut()
            .ok_or("resident Body context has no bound owner source")?
            .accept(request, input)
    }

    pub(in crate::installed_std::body_kernel) fn poll_conversation_context(
        &mut self,
    ) -> Result<(), String> {
        if let Some(host) = &mut self.conversation_context {
            host.poll(&mut self.scheduler)?;
        }
        Ok(())
    }

    pub(in crate::installed_std::body_kernel) fn conversation_context_pending(&self) -> bool {
        self.conversation_context
            .as_ref()
            .is_some_and(BodyConversationContextHost::is_pending)
    }

    pub(in crate::installed_std::body_kernel) fn cancel_conversation_context(
        &mut self,
        request: conduit_kernel::scheduler::HostCallCancellation,
    ) -> Result<(), String> {
        self.conversation_context
            .as_mut()
            .ok_or("resident Body context has no bound owner source")?
            .cancel();
        self.scheduler
            .complete_host_call(
                request.node,
                request.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Cancelled,
                    output: None,
                    failure: None,
                },
            )
            .map_err(|error| format!("resident Body context cancellation: {error:?}"))
    }
}
