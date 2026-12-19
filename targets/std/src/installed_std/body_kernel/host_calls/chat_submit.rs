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
        let max = self
            .chat_submit_limits
            .get(usize::from(request.node.0))
            .copied()
            .filter(|limit| *limit != 0)
            .map(u32::from)
            .ok_or("Chat submission has no selected message bound")?;
        super::super::super::chat_state_back::submit::complete(
            &mut self.scheduler,
            request,
            owner,
            max,
        )
    }
}
