//! One bounded Body-owned turn accepted from the selected recognition commit.
use super::chat_ingress::{ChatIngress, ResidentChatIngress};
use crate::durable_host_control::{
    prepare_committed_turn_bytes, PreparedSpokenTurn, SpokenAttention,
};
use conduit_body::{BodyPlan, BodyPlayIdentity, PreparedBodyFragment, Wake};
use conduit_core::{ConnectionTrack, HostAdvertisement, PortDirection};
use conduit_face::{Face, MaskShow};
use conduit_std_host::{
    spoken_face_mask::ReaderCommand, CommittedMemberFragments, MemberFragmentPreparationReceipt,
};

const TURN_BYTES: usize = conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES;

pub(super) struct CommittedTurn {
    fragment_index: usize,
    port: conduit_core::PortId,
    sequence: Option<u64>,
    last_received: Option<u64>,
    last_answered: Option<u64>,
    last_chat_submitted: Option<u64>,
    last_chat_unavailable: Option<u64>,
    last_reading_unavailable: Option<u64>,
    chat: Option<ChatIngress>,
    length: usize,
    bytes: [u8; TURN_BYTES],
    attention: SpokenAttention,
    routed: Option<PreparedSpokenTurn>,
    direct_property: Option<ReaderCommand>,
    property_checked: bool,
}

impl CommittedTurn {
    pub(super) fn prepare(
        wake: &Wake,
        plan: &BodyPlan,
        host: &HostAdvertisement,
        receipt: &MemberFragmentPreparationReceipt,
        body_name: &str,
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
            let first = body_name.split_whitespace().next().unwrap_or(body_name);
            let aliases = [body_name, first];
            let count = if first == body_name { 1 } else { 2 };
            let addresses = conduit_text::AddressSet::new(&aliases[..count])
                .map_err(|error| format!("bound Body address refused: {error:?}"))?;
            selected = Some(Self {
                fragment_index,
                port: port.front_port_id.clone(),
                sequence: None,
                last_received: None,
                last_answered: None,
                last_chat_submitted: None,
                last_chat_unavailable: None,
                last_reading_unavailable: None,
                chat: ChatIngress::prepare(scope, receipt)?,
                length: 0,
                bytes: [0; TURN_BYTES],
                attention: SpokenAttention::new(
                    receipt.global_play.clone(),
                    addresses,
                    std::time::Duration::from_secs(45),
                ),
                routed: None,
                direct_property: None,
                property_checked: false,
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
        let mut oversized = false;
        let observed = fragment.runtime_mut().deliver_local_fore(
            &self.port,
            ConnectionTrack::Payload,
            |_, sequence, bytes| {
                let Some(destination) = self.bytes.get_mut(..bytes.len()) else {
                    oversized = true;
                    return false;
                };
                destination.copy_from_slice(bytes);
                self.length = bytes.len();
                self.sequence = Some(sequence);
                true
            },
        );
        match &observed {
            Ok(true) => self.last_received = self.sequence,
            Err(_) => self.clear(),
            Ok(false) => {}
        }
        if oversized {
            return Err("committed speech Fore exceeded its bounded turn storage".into());
        }
        observed
    }

    pub(super) fn is_pending(&self) -> bool {
        self.sequence.is_some()
    }

    pub(super) fn needs_route(&self) -> bool {
        self.is_pending() && self.routed.is_none()
    }

    pub(super) fn select_direct_property(
        &mut self,
        play: &BodyPlayIdentity,
    ) -> Result<Option<&ReaderCommand>, String> {
        if self.is_pending() && !self.property_checked {
            self.property_checked = true;
            match self
                .attention
                .select_direct_property(play, &self.bytes[..self.length])
                .map_err(|error| error.detail())?
            {
                Some(Ok(command)) => self.direct_property = Some(command),
                Some(Err(())) => self.clear(),
                None => {}
            }
        }
        Ok(self.direct_property.as_ref())
    }

    pub(super) fn complete_direct_property(
        &mut self,
        play: &BodyPlayIdentity,
    ) -> Result<(), String> {
        if self.direct_property.is_some() {
            let sequence = self
                .sequence
                .ok_or("spoken property reply has no received turn")?;
            self.attention
                .response_finished(play, std::time::Instant::now())
                .map_err(|error| error.detail())?;
            self.last_answered = Some(sequence);
            self.clear();
        }
        Ok(())
    }

    pub(super) fn receipt(
        &self,
        preparation: &MemberFragmentPreparationReceipt,
    ) -> Option<serde_json::Value> {
        let last_received = self.last_received?;
        let fragment = preparation.fragments.get(self.fragment_index)?;
        Some(serde_json::json!({
            "fragment_play": fragment.play,
            "fore": self.port,
            "last_received_sequence": last_received,
            "last_drained_property_sequence": self.last_answered,
            "last_submitted_chat_sequence": self.last_chat_submitted,
            "last_unavailable_chat_sequence": self.last_chat_unavailable,
            "last_unavailable_reading_sequence": self.last_reading_unavailable,
            "pending_sequence": self.sequence,
        }))
    }

    fn clear(&mut self) {
        self.bytes[..self.length].fill(0);
        self.length = 0;
        self.sequence = None;
        self.property_checked = false;
        self.direct_property = None;
        self.routed = None;
    }

    pub(super) fn route(
        &mut self,
        origin: PreparedBodyFragment<'_>,
        play: &BodyPlayIdentity,
        face: &Face,
        show: &MaskShow,
    ) -> Result<(), String> {
        let Some(sequence) = self.sequence.filter(|_| self.routed.is_none()) else {
            return Ok(());
        };
        let routed = prepare_committed_turn_bytes(
            face,
            show,
            play,
            origin,
            &self.bytes[..self.length],
            &mut self.attention,
            sequence
                .checked_add(1)
                .ok_or("spoken turn sequence exhausted")?,
        )
        .map_err(|error| error.detail())?;
        match routed {
            PreparedSpokenTurn::Listening(_) => self.clear(),
            PreparedSpokenTurn::Reading(_) => {
                // This coordinator can deliver a selected direct property above
                // or forward Chat. It has no receiver for a separate reading.
                self.last_reading_unavailable = Some(sequence);
                self.clear();
            }
            PreparedSpokenTurn::ChatUnavailable => {
                self.last_chat_unavailable = Some(sequence);
                self.clear();
            }
            chat @ PreparedSpokenTurn::Chat(_) => self.routed = Some(chat),
        }
        Ok(())
    }

    pub(super) fn deliver_chat(
        &mut self,
        active: &mut CommittedMemberFragments,
        resident: Option<&mut ResidentChatIngress>,
    ) -> Result<(), String> {
        let (Some(sequence), Some(PreparedSpokenTurn::Chat(interaction))) =
            (self.sequence, self.routed.as_ref())
        else {
            return Ok(());
        };
        let accepted = match (self.chat.as_mut(), resident) {
            (Some(chat), None) => chat.offer(interaction, active)?,
            (None, Some(chat)) => chat.offer(interaction)?,
            (Some(_), Some(_)) => return Err("spoken chat has two selected input routes".into()),
            (None, None) => {
                self.last_chat_unavailable = Some(sequence);
                self.clear();
                return Ok(());
            }
        };
        if accepted {
            self.last_chat_submitted = Some(sequence);
            self.clear();
        }
        Ok(())
    }

    pub(super) fn fragment_index(&self) -> usize {
        self.fragment_index
    }
}
