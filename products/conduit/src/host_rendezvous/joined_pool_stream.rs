//! Poll one selected pool member while its joined Line remains interruptible.

use super::{JoinedIngress, RendezvousLine, decode_joined, receive_joined};
use conduit_core::{ActivePlayIdentity, Plan, PoolSelectionEvidence};
use std::{path::Path, time::Duration};

#[derive(Default)]
pub(super) struct JoinedPoolStream {
    streamed: bool,
    poll_due: bool,
}

impl JoinedPoolStream {
    pub(super) fn prepared(&mut self, streamed: bool) {
        self.streamed = streamed;
        self.poll_due = false;
    }

    pub(super) fn exchanged(&mut self) {
        self.poll_due = self.streamed;
    }

    pub(super) fn receive(
        &mut self,
        state_dir: &Path,
        line: &mut impl RendezvousLine,
        active: Option<&ActivePlayIdentity>,
    ) -> Result<JoinedIngress, String> {
        while self.poll_due {
            if let Some(frame) = line.poll_receive(Duration::from_millis(25))? {
                return decode_joined(frame);
            }
            let active = active.ok_or("pool poll lost its retained remote Play")?;
            let exchange = crate::durable_host_control::poll_pool_stream(
                state_dir,
                active.active_play_id.as_str(),
            )?;
            for response in exchange.responses {
                line.send(&response)?;
            }
            self.poll_due = exchange.active;
        }
        receive_joined(line)
    }
}

pub(super) fn requires_stream(
    plan: &Plan,
    selection: &PoolSelectionEvidence,
    line: &impl RendezvousLine,
) -> Result<bool, String> {
    let streamed =
        plan.fragments
            .iter()
            .flat_map(|fragment| &fragment.shared_pools)
            .find(|pool| pool.pool_id == selection.pool_id)
            .is_some_and(|pool| {
                pool.member_front.outputs().iter().any(|port| {
                    port.value_kind.as_str() == conduit_ai::GENERATED_TEXT_CHUNK_VALUE_KIND
                })
            });
    if streamed && !line.supports_interruptible_exchange() {
        return Err("streamed pool requires an interruptible joined Line".into());
    }
    Ok(streamed)
}
