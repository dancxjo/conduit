//! Return the exact owner's admitted Chat message through the bounded Host Call.
use super::*;

impl BodyKernel<'_> {
    pub(super) fn perform_chat_submission(
        &mut self,
        request: HostCallRequest,
        fore_output: &mut Option<&mut dyn crate::body_execution::BodyForeOutputAdapter>,
    ) -> Result<(), String> {
        let owner = fore_output
            .as_mut()
            .and_then(|adapter| adapter.chat_interaction_host())
            .ok_or("Chat Host Call lost its admitted owner receiver")?;
        let bytes = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("Chat interaction Host Call input: {error:?}"))?;
        let max = self
            .chat_submit_limits
            .get(usize::from(request.node.0))
            .copied()
            .filter(|limit| *limit != 0)
            .map(u32::from)
            .ok_or("Chat submission has no selected message bound")?;
        let mut scratch = [0; conduit_chat::MAXIMUM_CHAT_MESSAGE_BYTES as usize];
        let bounded = scratch
            .get_mut(..max as usize)
            .ok_or("Chat submission exceeds its bounded worker scratch")?;
        let written = owner.copy_admitted_message(bytes, bounded).ok();
        let text = written
            .and_then(|written| bounded.get(..written))
            .filter(|bytes| !bytes.is_empty() && core::str::from_utf8(bytes).is_ok());
        let output = text
            .map(|text| {
                let value = self
                    .scheduler
                    .store_host_value(text)
                    .map_err(|error| format!("store admitted Chat message: {error:?}"))?;
                BoundedValueRef::new(value, max)
                    .map_err(|error| format!("bound admitted Chat message: {error:?}"))
            })
            .transpose()?;
        self.scheduler
            .complete_host_call(
                request.node,
                request.request,
                HostCallOutcome {
                    disposition: if output.is_some() {
                        HostCallDisposition::Completed
                    } else {
                        HostCallDisposition::Denied
                    },
                    output,
                    failure: output.is_none().then_some(conduit_kernel::Failure {
                        code: conduit_kernel::FailureCode::HostCallDenied,
                        detail: 0,
                    }),
                },
            )
            .map_err(|error| format!("complete Chat submission Host Call: {error:?}"))?;
        if output.is_some() {
            owner.complete_submission(request)?;
        }
        Ok(())
    }
}
