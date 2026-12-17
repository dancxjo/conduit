//! Poll one selected pool member while its joined Line remains interruptible.

use super::{decode_joined, receive_joined, JoinedIngress, RendezvousLine};
use conduit_core::{ActivePlayIdentity, Plan, PoolSelectionEvidence};
use std::{path::Path, time::Duration};

pub(super) struct JoinedPoolStream<'a> {
    state_dir: &'a Path,
    stream: Option<ActivePlayIdentity>,
    poll_due: bool,
}

impl<'a> JoinedPoolStream<'a> {
    pub(super) fn new(state_dir: &'a Path) -> Self {
        Self {
            state_dir,
            stream: None,
            poll_due: false,
        }
    }

    pub(super) fn prepared(&mut self, streamed: bool, identity: &ActivePlayIdentity) {
        self.stream = streamed.then(|| identity.clone());
        self.poll_due = false;
    }

    pub(super) fn exchanged(&mut self) {
        self.poll_due = self.stream.is_some();
    }

    pub(super) fn released(&mut self) {
        self.stream = None;
        self.poll_due = false;
    }

    pub(super) fn receive(
        &mut self,
        line: &mut impl RendezvousLine,
    ) -> Result<JoinedIngress, String> {
        // Check for queued peer control before polling the provider. An
        // exchange may have just opened output credit for an already ready chunk.
        let mut peer_wait = Duration::from_millis(1);
        while self.poll_due {
            if let Some(frame) = line.poll_receive(peer_wait)? {
                return decode_joined(frame);
            }
            peer_wait = Duration::from_millis(25);
            let active = self
                .stream
                .as_ref()
                .ok_or("pool poll lost its retained remote Play")?;
            let exchange = crate::durable_host_control::poll_pool_stream(
                self.state_dir,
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

impl Drop for JoinedPoolStream<'_> {
    fn drop(&mut self) {
        if let Some(active) = self.stream.as_ref() {
            if let Err(error) = crate::durable_host_control::release_remote(self.state_dir, active)
            {
                eprintln!("release disconnected pool stream: {error}");
            }
        }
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
