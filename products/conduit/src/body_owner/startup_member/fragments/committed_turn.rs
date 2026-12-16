//! One bounded Body-owned turn accepted from the selected recognition commit.
use conduit_body::{BodyPlan, PreparedBodyFragment, Wake};
use conduit_core::{ConnectionTrack, HostAdvertisement, PortDirection};
use conduit_std_host::{CommittedMemberFragments, MemberFragmentPreparationReceipt};

const TURN_BYTES: usize = conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES;

pub(super) struct CommittedTurn {
    fragment_index: usize,
    port: conduit_core::PortId,
    sequence: Option<u64>,
    length: usize,
    bytes: [u8; TURN_BYTES],
}

impl CommittedTurn {
    pub(super) fn prepare(
        wake: &Wake,
        plan: &BodyPlan,
        host: &HostAdvertisement,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Result<Option<Self>, String> {
        let scope = PreparedBodyFragment::prepare_for_host(wake, plan, &receipt.global_play, host)
            .map_err(|_| "committed speech requires the current coordinator assignment")?;
        let mut selected = None;
        for origin in scope.local_fragments() {
            let origin = origin.map_err(|_| "committed speech fragment scope changed")?;
            let fragment = origin.fragment();
            let exports_turn = fragment.fore_ports.iter().any(|port| {
                port.direction == PortDirection::Output
                    && port.front_port_id.as_str() == "turn"
                    && port.value_kind.as_str() == conduit_tongues::CHAT_MESSAGE_VALUE_KIND
            });
            if !exports_turn {
                continue;
            }
            let port = crate::durable_host_control::selected_commit_fore(fragment)
                .map_err(|error| error.detail())?;
            let Some(fragment_index) = receipt.fragments.iter().position(|item| {
                item.fragment_id == fragment.fragment_id && item.play.plan_id == fragment.plan_id
            }) else {
                continue; // The resident kernel owns this Fore, if selected there.
            };
            if selected.is_some() || port.selected_line.is_some() {
                return Err("coordinator requires one exact local committed speech Fore".into());
            }
            selected = Some(Self {
                fragment_index,
                port: port.front_port_id.clone(),
                sequence: None,
                length: 0,
                bytes: [0; TURN_BYTES],
            });
        }
        Ok(selected)
    }

    pub(super) fn poll(&mut self, active: &mut CommittedMemberFragments) -> Result<bool, String> {
        if self.sequence.is_some() {
            return Ok(false);
        }
        let fragment = active
            .get_mut(self.fragment_index)
            .ok_or("committed speech fragment is no longer active")?;
        let observed = fragment.runtime_mut().deliver_local_fore(
            &self.port,
            ConnectionTrack::Payload,
            |_, sequence, bytes| {
                self.bytes[..bytes.len()].copy_from_slice(bytes);
                self.length = bytes.len();
                self.sequence = Some(sequence);
                true
            },
        );
        if observed.is_err() {
            self.length = 0;
            self.sequence = None;
        }
        observed
    }
}
