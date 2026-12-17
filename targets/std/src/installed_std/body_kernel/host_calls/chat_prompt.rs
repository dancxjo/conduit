//! The existing Chat prompt provider, indexed by the lowered resident node.
use super::*;
use crate::installed_std::body_chat_prompt_back::{self, BodyChatPromptHost};

pub(in crate::installed_std::body_kernel) fn handles(contract: &str) -> bool {
    matches!(
        contract,
        conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION
            | conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION
            | conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION
    )
}

pub(in crate::installed_std::body_kernel) fn retained_table_bytes(nodes: usize) -> usize {
    nodes * core::mem::size_of::<Option<BodyChatPromptHost>>()
}

pub(in crate::installed_std::body_kernel) struct ResidentChatPrompts {
    hosts: Vec<Option<BodyChatPromptHost>>,
    provider_backing: usize,
}

impl ResidentChatPrompts {
    pub(in crate::installed_std::body_kernel) fn prepare(
        fragments: &[&PlanFragment],
        nodes: usize,
    ) -> Self {
        if fragments
            .iter()
            .all(|fragment| body_chat_prompt_back::provider_preparation_bytes(fragment) == 0)
        {
            return Self {
                hosts: Vec::new(),
                provider_backing: 0,
            };
        }
        let mut hosts = Vec::with_capacity(nodes);
        let mut provider_backing = 0;
        for fragment in fragments {
            let prepared = body_chat_prompt_back::prepare_hosts(fragment);
            if prepared.is_empty() {
                hosts.extend((0..fragment.placements.len()).map(|_| None));
            } else {
                provider_backing += body_chat_prompt_back::provider_preparation_bytes(fragment)
                    - retained_table_bytes(fragment.placements.len());
                hosts.extend(prepared);
            }
        }
        Self {
            hosts,
            provider_backing,
        }
    }

    pub(in crate::installed_std::body_kernel) fn backing_bytes(&self) -> usize {
        retained_table_bytes(self.hosts.capacity()) + self.provider_backing
    }

    pub(super) fn complete(
        &mut self,
        scheduler: &mut InstalledScheduler,
        operation: &LoweredHostCall,
        request: HostCallRequest,
    ) -> Result<(), String> {
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("resident Chat input: {error:?}"))?;
        let output = self
            .hosts
            .get_mut(usize::from(request.node.0))
            .and_then(Option::as_mut)
            .ok_or("resident Chat has no admitted prompt provider")?
            .execute(operation.contract_id.as_str(), input)?
            .map(|bytes| scheduler.store_host_value(bytes))
            .transpose()
            .map_err(|error| format!("store resident Chat output: {error:?}"))?
            .map(|value| BoundedValueRef::new(value, operation.binding.maximum_output_bytes))
            .transpose()
            .map_err(|error| format!("bound resident Chat output: {error:?}"))?;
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
            .map_err(|error| format!("complete resident Chat operation: {error:?}"))
    }
}
