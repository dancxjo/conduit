//! Exact prepared Chat workspace for one admitted remote fragment.
use super::super::chat_state_back::{funding, ChatStateHost};
use super::*;
use conduit_std_offers::NATIVE_CHAT_STATE_IMPLEMENTATION;

pub(super) struct RemoteChatState(Vec<Option<ChatStateHost>>);

impl RemoteChatState {
    pub(super) fn preparation_bytes(fragment: &PlanFragment) -> Result<usize, String> {
        let selected = fragment.placements.iter().filter(|placement| {
            placement.implementation_id.as_str() == NATIVE_CHAT_STATE_IMPLEMENTATION
        });
        let mut selected = selected.peekable();
        if selected.peek().is_none() {
            return Ok(0);
        }
        let table = fragment
            .placements
            .len()
            .checked_mul(core::mem::size_of::<Option<ChatStateHost>>())
            .ok_or("remote Chat table backing overflow")?;
        selected.try_fold(table, |total, placement| {
            let (_, peak) = funding::budget(placement)?;
            total
                .checked_add(peak)
                .ok_or("remote Chat preparation backing overflow".into())
        })
    }

    pub(super) fn prepare(fragment: &PlanFragment) -> Result<Self, String> {
        Ok(Self(funding::prepare_body_hosts(
            &[fragment],
            fragment.placements.len(),
            true,
        )?))
    }

    pub(super) fn complete(
        &mut self,
        scheduler: &mut InstalledScheduler,
        request: HostCallRequest,
        contract: &str,
        maximum_output_bytes: u32,
    ) -> Result<(), String> {
        let host = self
            .0
            .get_mut(usize::from(request.node.0))
            .and_then(Option::as_mut)
            .ok_or("remote Chat Host Call has no exact prepared workspace")?;
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote Chat input: {error:?}"))?;
        let outcome = match host.execute_contract(contract, input) {
            Ok(encoded) => {
                let value = scheduler
                    .store_host_value(encoded)
                    .map_err(|error| format!("store remote Chat Face: {error:?}"))?;
                let output = BoundedValueRef::new(value, maximum_output_bytes)
                    .map_err(|error| format!("bound remote Chat Face: {error:?}"))?;
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(output),
                    failure: None,
                }
            }
            Err(refusal) => refusal.outcome(),
        };
        scheduler
            .complete_host_call(request.node, request.request, outcome)
            .map_err(|error| format!("complete remote Chat Host Call: {error:?}"))
    }
}
