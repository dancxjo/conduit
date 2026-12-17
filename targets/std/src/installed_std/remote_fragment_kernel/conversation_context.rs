//! The selected fragment's bounded request for the next Current Body context.
use super::*;
use conduit_kernel::scheduler::HostCallCancellation;

impl InstalledRemoteFragment {
    pub(super) fn begin_body_conversation_context(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        if request.input.value.byte_len != 0 {
            return Err("remote Body context request carries unexpected bytes".into());
        }
        if self.pending_body_context.is_some() {
            return Err("remote Body context has two pending requests".into());
        }
        self.pending_body_context = Some(request);
        Ok(true)
    }

    pub(crate) fn poll_body_conversation_context(
        &mut self,
        source: Option<&crate::BodyConversationContextSource>,
    ) -> Result<bool, String> {
        let Some(request) = self.pending_body_context else {
            return Ok(false);
        };
        let source =
            source.ok_or_else(|| "remote body context lost its admitted source".to_string())?;
        let poll = source.poll_after(self.delivered_body_context, |encoded| {
            self.scheduler.store_host_value(encoded)
        });
        let outcome = match poll {
            crate::hosted_body_conversation_context::BodyConversationContextPoll::Pending => {
                return Ok(false)
            }
            crate::hosted_body_conversation_context::BodyConversationContextPoll::Lost => {
                HostCallOutcome {
                    disposition: HostCallDisposition::Cancelled,
                    output: None,
                    failure: None,
                }
            }
            crate::hosted_body_conversation_context::BodyConversationContextPoll::Current {
                fingerprint,
                value,
            } => {
                self.delivered_body_context = Some(fingerprint);
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(
                        BoundedValueRef::new(
                            value
                                .map_err(|error| format!("store remote body context: {error:?}"))?,
                            conduit_body::MAXIMUM_BODY_CONVERSATION_CONTEXT_BYTES as u32,
                        )
                        .map_err(|error| format!("bound remote body context: {error:?}"))?,
                    ),
                    failure: None,
                }
            }
        };
        self.complete_host_call(request, outcome)?;
        self.pending_body_context = None;
        Ok(true)
    }

    pub(crate) fn cancel_pending_body_conversation_context(
        &mut self,
        cancellation: HostCallCancellation,
    ) -> Result<bool, String> {
        let Some(request) = self.pending_body_context.filter(|request| {
            request.node == cancellation.node
                && request.call == cancellation.call
                && request.request == cancellation.request
        }) else {
            return Ok(false);
        };
        self.complete_host_call(
            request,
            HostCallOutcome {
                disposition: HostCallDisposition::Cancelled,
                output: None,
                failure: None,
            },
        )?;
        self.pending_body_context = None;
        Ok(true)
    }
}
