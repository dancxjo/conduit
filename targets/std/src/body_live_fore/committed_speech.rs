//! Finite ingress for committed user speech on one ordinary local Plan.
use super::*;

impl BodyLiveForeQueue {
    pub fn for_committed_speech_plan(
        plan: &Plan,
        control: RunControl,
        queue_slots: usize,
        maximum_turns: u16,
    ) -> Result<Self, String> {
        Self::prepare_committed_speech_flow(plan, control, queue_slots, maximum_turns, 1)
    }

    pub(super) fn prepare_committed_speech_flow(
        plan: &Plan,
        control: RunControl,
        queue_slots: usize,
        maximum_turns: u16,
        input_count: usize,
    ) -> Result<Self, String> {
        if !verify_plan(plan) || plan.fragments.len() != 1 || !plan.activations.is_empty() {
            return Err("committed speech requires one ordinary sealed local Plan".into());
        }
        if maximum_turns == 0
            || maximum_turns > 64
            || queue_slots == 0
            || queue_slots > MAX_LIVE_FORE_SLOTS
            || queue_slots > usize::from(maximum_turns)
        {
            return Err("committed speech queue exceeds its admitted bounds".into());
        }
        let fragment = &plan.fragments[0];
        let inputs = fragment
            .fore_ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input);
        let port = inputs
            .clone()
            .find(|port| port.value_kind.as_str() == conduit_tongues::CHAT_MESSAGE_VALUE_KIND)
            .ok_or("committed speech Fore is absent")?;
        if inputs.count() != input_count
            || port.temporal != (PortTemporal::Flow { closes: true })
            || port.track != ConnectionTrack::Payload
            || port.value_kind.as_str() != conduit_tongues::CHAT_MESSAGE_VALUE_KIND
            || port.abnormal_kind.is_some()
            || port.selected_line.is_some()
            || port.byte_capacity as usize != conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES
        {
            return Err("committed speech requires one local closing user-message Flow".into());
        }
        if port.gear_port_id.as_str() != "message"
            || !fragment.placements.iter().any(|placement| {
                placement.placement_id == port.placement_id
                    && placement.kind_id.as_str() == conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND
                    && placement.implementation_id.as_str()
                        == conduit_std_offers::RECOGNITION_TO_TEXT_STD_IMPLEMENTATION
            })
        {
            return Err(
                "committed speech is not routed to the installed transcript projection".into(),
            );
        }
        Ok(Self::bounded_local_flow(
            plan,
            port,
            control,
            queue_slots,
            maximum_turns,
        ))
    }
}
