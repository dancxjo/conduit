//! Exact resident Body dispatch of the existing conversation and text Backs.

use super::*;
use crate::installed_std::{
    body_chat_prompt_back::BodyChatPromptHost,
    body_conversation_context_back::BodyConversationContextHost,
};
use conduit_kernel::{scheduler::HostCallCancellation, NodeId};
use conduit_std_offers::{
    BODY_CHAT_CONTEXT_OPERATION, BODY_CHAT_MESSAGE_OPERATION, BODY_CHAT_RESPONSE_OPERATION,
    BODY_CONVERSATION_CONTEXT_OPERATION, MODEL_RESULT_TO_TEXT_OPERATION,
};

pub(in crate::installed_std::body_kernel) struct Conversation<'a> {
    prompts: Vec<(NodeId, BodyChatPromptHost)>,
    context: Option<(NodeId, BodyConversationContextHost<'a>)>,
}

pub(in crate::installed_std::body_kernel) fn supports(operation: &LoweredHostCall) -> bool {
    let target = match operation.contract_id.as_str() {
        BODY_CHAT_CONTEXT_OPERATION
        | BODY_CHAT_MESSAGE_OPERATION
        | BODY_CHAT_RESPONSE_OPERATION => conduit_chat::BODY_CHAT_PROMPT_KIND,
        BODY_CONVERSATION_CONTEXT_OPERATION => conduit_chat::BODY_CONVERSATION_CONTEXT_KIND,
        MODEL_RESULT_TO_TEXT_OPERATION => conduit_ai::MODEL_RESULT_FLOW_TO_TEXT_KIND,
        _ => return false,
    };
    operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == target)
}

impl<'a> Conversation<'a> {
    pub(in crate::installed_std::body_kernel) fn prepare(operations: &[LoweredHostCall]) -> Self {
        let prompts = operations
            .iter()
            .filter(|op| supports(op) && op.contract_id.as_str() == BODY_CHAT_MESSAGE_OPERATION)
            .map(|op| (op.node, BodyChatPromptHost::new()))
            .collect();
        Self {
            prompts,
            context: None,
        }
    }

    pub(in crate::installed_std::body_kernel) fn poll(
        &mut self,
        scheduler: &mut InstalledScheduler,
    ) -> Result<(), String> {
        if let Some((_, host)) = &mut self.context {
            host.poll(scheduler)?;
        }
        Ok(())
    }

    pub(in crate::installed_std::body_kernel) fn is_pending(&self) -> bool {
        self.context
            .as_ref()
            .is_some_and(|(_, host)| host.is_pending())
    }

    pub(in crate::installed_std::body_kernel) fn cancel(
        &mut self,
        operation: &LoweredHostCall,
        cancellation: HostCallCancellation,
        scheduler: &mut InstalledScheduler,
    ) -> Result<(), String> {
        if operation.contract_id.as_str() == BODY_CONVERSATION_CONTEXT_OPERATION {
            let (_, host) = self
                .context
                .as_mut()
                .filter(|(node, _)| *node == cancellation.node)
                .ok_or("Body context cancellation has no selected source")?;
            host.cancel();
        }
        scheduler
            .complete_host_call(
                cancellation.node,
                cancellation.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Cancelled,
                    output: None,
                    failure: None,
                },
            )
            .map_err(|error| format!("cancel Body conversation call: {error:?}"))
    }

    pub(super) fn execute(
        &mut self,
        operation: &LoweredHostCall,
        request: HostCallRequest,
        scheduler: &mut InstalledScheduler,
    ) -> Result<(), String> {
        if request.node != operation.node
            || request.call != operation.call
            || request.input.admitted_bytes != operation.binding.maximum_input_bytes
        {
            return Err("Body conversation call differs from the selected operation".into());
        }
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("Body conversation input: {error:?}"))?;
        let projected;
        let bytes = match operation.contract_id.as_str() {
            BODY_CONVERSATION_CONTEXT_OPERATION => {
                let (_, host) = self
                    .context
                    .as_mut()
                    .filter(|(node, _)| *node == request.node)
                    .ok_or("Body conversation context has no selected source")?;
                return host.accept(request, input);
            }
            MODEL_RESULT_TO_TEXT_OPERATION => {
                projected = conduit_ai::project_generated_text(input);
                projected.as_deref().map(Some).map_err(|_| ())
            }
            contract => self
                .prompts
                .iter_mut()
                .find(|(node, _)| *node == request.node)
                .ok_or("Body conversation prompt has no prepared state")?
                .1
                .execute(contract, input)
                .map_err(|_| ()),
        };
        let (disposition, output) = match bytes {
            Ok(bytes) => {
                let output = bytes
                    .map(|bytes| {
                        let value = scheduler.store_host_value(bytes).map_err(|error| {
                            format!("store Body conversation output: {error:?}")
                        })?;
                        BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                            .map_err(|error| format!("bound Body conversation output: {error:?}"))
                    })
                    .transpose()?;
                (HostCallDisposition::Completed, output)
            }
            Err(()) => (HostCallDisposition::Denied, None),
        };
        scheduler
            .complete_host_call(
                request.node,
                request.request,
                HostCallOutcome {
                    disposition,
                    output,
                    failure: None,
                },
            )
            .map_err(|error| format!("complete Body conversation call: {error:?}"))
    }
}

impl<'a> BodyKernel<'a> {
    pub(crate) fn prepare_conversation(
        &mut self,
        wake: &conduit_body::Wake,
        source: Option<&'a crate::BodyConversationContextSource>,
    ) -> Result<(), String> {
        let mut contexts = self.operations.iter().filter(|op| {
            op.contract_id.as_str() == BODY_CONVERSATION_CONTEXT_OPERATION && supports(op)
        });
        let Some(operation) = contexts.next() else {
            return Ok(());
        };
        if contexts.next().is_some() {
            return Err("Body conversation requires one selected current-context source".into());
        }
        let source = source
            .filter(|source| source.matches_wake(wake))
            .ok_or("Body conversation context source differs from the current Wake")?;
        self.conversation.context = Some((
            operation.node,
            BodyConversationContextHost::new(Some(source)),
        ));
        Ok(())
    }
}
