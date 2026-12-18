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
                .ok_or_else(|| "remote Chat preparation backing overflow".into())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_chat_workspace_fits_its_remote_preparation_bound() {
        let (_, plan) = super::super::super::chat_state_back::tests::checked_plan();
        let fragment = &plan.fragments[0];
        let probe = crate::allocation_probe::begin();
        let bound = RemoteChatState::preparation_bytes(fragment).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        let state = RemoteChatState::prepare(fragment).unwrap();
        let mut hosts = state.0.iter().flatten();
        let workspace = hosts.next().expect("selected Chat state workspace");
        assert!(hosts.next().is_none());
        let retained = workspace.retained_heap_bytes().unwrap()
            + state.0.capacity() * core::mem::size_of::<Option<ChatStateHost>>();
        assert!(
            retained <= bound,
            "{retained} retained bytes exceed {bound}"
        );
    }

    #[test]
    fn admitted_remote_chat_dispatches_the_selected_connection_call() {
        let (host, plan) = super::super::super::chat_state_back::tests::checked_plan();
        let mut runtime =
            InstalledRemoteFragment::prepare(host.advertisement(), &plan.fragments[0], 1).unwrap();
        let request = (0..8)
            .find_map(|_| {
                runtime.step().unwrap();
                runtime.next_host_request()
            })
            .expect("the checked live source reaches the Chat Host Call");
        let work = runtime.host_request_view(request).unwrap();
        assert_eq!(
            work.contract_id.as_str(),
            conduit_chat::CHAT_STATE_CONNECTION_HOST_CALL
        );
        assert_eq!(work.input, &conduit_core::InfoBool::new(true).encode());
        assert!(runtime.complete_portable_host_call(request).unwrap());
        runtime.step().unwrap();
    }
}
