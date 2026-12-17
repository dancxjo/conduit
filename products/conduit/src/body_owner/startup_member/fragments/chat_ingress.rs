//! Deliver a spoken Mask's ordinary chat action to its selected local Plot.
use conduit_body::PreparedBodyFragment;
use conduit_core::{
    ActivePlayIdentity, ConfigurationValue, ConnectionTrack, PortDirection, PortId, PortTemporal,
};
use conduit_face::{FaceInteraction, FACE_INTERACTION_VALUE_KIND, MAX_FACE_INTERACTION_BYTES};
use conduit_kernel::scheduler::RemoteIngressOutcome;
use conduit_std_host::{CommittedMemberFragments, MemberFragmentPreparationReceipt};

pub(super) struct ChatIngress {
    fragment: usize,
    play: ActivePlayIdentity,
    port: PortId,
    bytes: Vec<u8>,
    next_sequence: u64,
}

impl ChatIngress {
    pub(super) fn prepare(
        scope: PreparedBodyFragment<'_>,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Result<Option<Self>, String> {
        let mut selected = None;
        for origin in scope.local_fragments() {
            let origin = origin.map_err(|_| "chat interaction fragment scope changed")?;
            let fragment = origin.fragment();
            let Some((index, prepared)) =
                receipt.fragments.iter().enumerate().find(|(_, prepared)| {
                    prepared.fragment_id == fragment.fragment_id
                        && prepared.play.plan_id == fragment.plan_id
                })
            else {
                continue;
            };
            for port in fragment.fore_ports.iter().filter(|port| {
                port.front_port_id.as_str() == "chat-interaction"
                    && port.direction == PortDirection::Input
                    && port.track == ConnectionTrack::Payload
                    && port.temporal == (PortTemporal::Flow { closes: true })
                    && port.selected_line.is_none()
                    && port.value_kind.as_str() == FACE_INTERACTION_VALUE_KIND
                    && port.gear_port_id.as_str() == "interaction"
                    && port.byte_capacity as usize <= MAX_FACE_INTERACTION_BYTES
            }) {
                let matches_chat = fragment.placements.iter().any(|placement| {
                    placement.placement_id == port.placement_id
                        && placement.kind_id.as_str() == conduit_chat::CHAT_SUBMIT_KIND
                        && placement.kind_contract_revision.as_str()
                            == conduit_chat::CHAT_SUBMIT_REVISION
                        && placement.configuration.iter().any(|entry| {
                            entry.key == "action"
                                && matches!(&entry.value, ConfigurationValue::Text(action)
                                if action == conduit_chat::CHAT_SEND_ACTION)
                        })
                });
                if !matches_chat {
                    continue;
                }
                if selected.is_some() {
                    return Err("spoken chat requires one exact local interaction Fore".into());
                }
                selected = Some(Self {
                    fragment: index,
                    play: prepared.play.clone(),
                    port: port.front_port_id.clone(),
                    bytes: Vec::with_capacity(port.byte_capacity as usize),
                    next_sequence: 0,
                });
            }
        }
        Ok(selected)
    }

    /// Retain the same interaction bytes and Cord sequence for a pressured Fore.
    pub(super) fn offer(
        &mut self,
        interaction: &FaceInteraction,
        active: &mut CommittedMemberFragments,
    ) -> Result<bool, String> {
        let fragment = active
            .get_mut(self.fragment)
            .filter(|fragment| fragment.identity() == &self.play)
            .ok_or("spoken chat lost its exact selected fragment Play")?;
        let sequence = self.next_sequence;
        let next = sequence
            .checked_add(1)
            .ok_or("spoken chat Fore sequence exhausted")?;
        if self.bytes.is_empty() {
            interaction
                .encode_within(&mut self.bytes)
                .map_err(|error| format!("spoken chat exceeds its admitted carrier: {error:?}"))?;
        }
        match fragment
            .runtime_mut()
            .admit_local_fore_input(&self.port, sequence, &self.bytes)?
        {
            RemoteIngressOutcome::Accepted { sequence: accepted } if sequence == accepted => {
                self.next_sequence = next;
                self.bytes.fill(0);
                self.bytes.clear();
                Ok(true)
            }
            RemoteIngressOutcome::Full { sequence: blocked } if sequence == blocked => Ok(false),
            _ => Err("spoken chat acknowledgement has an unexpected Fore sequence".into()),
        }
    }
}
