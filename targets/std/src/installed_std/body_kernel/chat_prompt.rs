//! The ordinary Body Chat prompt Host Calls at one funded node.
use super::*;
use crate::hosted_body_conversation_context::BodyConversationContextPoll;
use conduit_kernel::NodeId;

pub(super) struct ChatPrompt {
    node: NodeId,
    host: super::super::body_chat_prompt_back::BodyChatPromptHost,
}

pub(super) fn supports(gear: &conduit_core::PlannedGear) -> bool {
    gear.implementation_id.as_str() == conduit_std_offers::BODY_CHAT_TURN_PROMPT_STD_IMPLEMENTATION
}

pub(super) fn handles(operation: &LoweredHostCall) -> bool {
    matches!(
        operation.contract_id.as_str(),
        conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION
            | conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION
            | conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION
    )
}

pub(super) fn backing_bytes() -> usize {
    use conduit_chat::{
        BodyChatHistoryItem, BodyChatMessage, MAXIMUM_BODY_CHAT_CONTEXT_BYTES,
        MAXIMUM_BODY_CHAT_HISTORY_ITEMS, MAXIMUM_BODY_CHAT_INSTRUCTION_BYTES,
        MAXIMUM_BODY_CHAT_PROMPT_BYTES, MAXIMUM_BODY_CONVERSATIONAL_SUMMARY_BYTES,
    };
    use std::mem::size_of;
    let history = MAXIMUM_BODY_CHAT_HISTORY_ITEMS
        * (size_of::<BodyChatHistoryItem>() + BodyChatMessage::MAXIMUM_BYTES);
    // Live and staged contexts, decoded metadata, and the model summary.
    // Prompt serialization itself uses one fixed byte envelope.
    let context = 2
        * (MAXIMUM_BODY_CHAT_CONTEXT_BYTES
            + conduit_body::MAXIMUM_CONVERSATION_LINES
                * size_of::<conduit_body::BodyConversationLine>()
            + conduit_body::MAXIMUM_CONVERSATION_HOSTS
                * size_of::<conduit_body::BodyConversationHost>()
            + (conduit_body::MAXIMUM_CONVERSATION_PLOTS
                + conduit_body::MAXIMUM_CONVERSATION_SIGNS)
                * size_of::<String>()
            + MAXIMUM_BODY_CONVERSATIONAL_SUMMARY_BYTES);
    size_of::<ChatPrompt>()
        + history
        + context
        + MAXIMUM_BODY_CHAT_INSTRUCTION_BYTES
        + 2 * MAXIMUM_BODY_CHAT_PROMPT_BYTES
        + 2 * BodyChatMessage::MAXIMUM_BYTES
}

impl ChatPrompt {
    pub(super) fn prepare(
        partitions: &[BodyPlotPlan],
        maps: &[KernelIdentityMap],
        context: Option<&crate::BodyConversationContextSource>,
    ) -> Result<Option<Self>, String> {
        let mut selected = partitions
            .iter()
            .flat_map(|part| &part.plan.fragments)
            .flat_map(|fragment| {
                fragment
                    .placements
                    .iter()
                    .filter(|gear| supports(gear))
                    .map(move |gear| (fragment, gear))
            });
        let Some((fragment, gear)) = selected.next() else {
            return Ok(None);
        };
        if selected.next().is_some() {
            return Err("funded Body requires one Chat prompt route".into());
        }
        let node = maps
            .iter()
            .find(|map| map.plan_id == fragment.plan_id && map.fragment_id == fragment.fragment_id)
            .and_then(|map| map.node_for_placement(&gear.placement_id))
            .ok_or("Chat prompt has no exact lowered node")?;
        let mut host =
            super::super::body_chat_prompt_back::BodyChatPromptHost::from_placement(gear);
        let context = context.ok_or("Chat prompt has no prepared owner context")?;
        let ready = context.poll_after(None, |input| {
            host.execute(conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION, input)
                .map(|_| ())
        });
        match ready {
            BodyConversationContextPoll::Current { value, .. } => value?,
            BodyConversationContextPoll::Pending => {
                return Err("Chat prompt has no published Wake context".into())
            }
            BodyConversationContextPoll::Lost => {
                return Err("Chat prompt owner context was lost".into())
            }
        }
        Ok(Some(Self { node, host }))
    }

    pub(super) fn dispatch(
        &mut self,
        scheduler: &mut InstalledScheduler,
        operation: &LoweredHostCall,
        request: HostCallRequest,
    ) -> Result<(), String> {
        if request.node != self.node {
            return Err("Chat prompt call differs from its selected node".into());
        }
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("Chat prompt input: {error:?}"))?;
        let output = self
            .host
            .execute(operation.contract_id.as_str(), input)?
            .map(|bytes| scheduler.store_host_value(bytes))
            .transpose()
            .map_err(|error| format!("Chat prompt output: {error:?}"))?
            .map(|value| BoundedValueRef::new(value, operation.binding.maximum_output_bytes))
            .transpose()
            .map_err(|error| format!("Chat prompt output extent: {error:?}"))?;
        scheduler
            .complete_host_call(
                request.node,
                request.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output,
                    failure: None,
                },
            )
            .map_err(|error| format!("Chat prompt completion: {error:?}"))
    }
}
