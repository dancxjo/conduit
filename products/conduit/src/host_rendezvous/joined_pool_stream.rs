//! Retain one joined pool member and poll its streamed outputs.

use super::{decode_joined, receive_joined, JoinedIngress, RendezvousLine};
use conduit_core::{ActivePlayIdentity, Plan, PoolSelectionEvidence};
use std::{path::Path, time::Duration};

pub(super) struct JoinedPoolStream<'a> {
    state_dir: &'a Path,
    member: Option<PreparedPoolMember>,
    poll_due: bool,
}

struct PreparedPoolMember {
    identity: ActivePlayIdentity,
    streamed: bool,
}

impl<'a> JoinedPoolStream<'a> {
    pub(super) fn new(state_dir: &'a Path) -> Self {
        Self {
            state_dir,
            member: None,
            poll_due: false,
        }
    }

    pub(super) fn prepared(&mut self, streamed: bool, identity: &ActivePlayIdentity) {
        self.member = Some(PreparedPoolMember {
            identity: identity.clone(),
            streamed,
        });
        self.poll_due = false;
    }

    pub(super) fn exchanged(&mut self) {
        self.poll_due = self.member.as_ref().is_some_and(|member| member.streamed);
    }

    pub(super) fn released(&mut self) {
        self.member = None;
        self.poll_due = false;
    }

    pub(super) fn receive(
        &mut self,
        line: &mut impl RendezvousLine,
    ) -> Result<JoinedIngress, String> {
        while self.poll_due {
            if let Some(frame) = line.poll_receive(Duration::from_millis(25))? {
                return decode_joined(frame);
            }
            let active = self
                .member
                .as_ref()
                .ok_or("pool poll lost its retained remote Play")?;
            let exchange = crate::durable_host_control::poll_pool_stream(
                self.state_dir,
                active.identity.active_play_id.as_str(),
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
        if let Some(member) = self.member.as_ref() {
            if let Err(error) =
                crate::durable_host_control::release_remote(self.state_dir, &member.identity)
            {
                eprintln!("release disconnected pool member: {error}");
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
