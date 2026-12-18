//! One staging slot for the exact local resident interaction Fore.
use super::*;

impl BodyLiveForeQueue {
    /// Prepare the sealed Fore for an acknowledged Show producer. The caller
    /// binds the owner placement and funds this slot before starting the Play.
    pub fn for_face_interaction_plan(
        plan: &Plan,
        owner: &conduit_core::PlacementId,
        control: RunControl,
        maximum_items: u16,
    ) -> Result<Self, String> {
        Self::for_face_interaction_fore(
            plan,
            owner,
            &conduit_core::port_id("interaction"),
            control,
            maximum_items,
        )
    }

    /// Prepare a queue for an explicitly named resident interaction Fore.
    /// The declared host-side Gear port and the sealed placement stay exact.
    pub fn for_face_interaction_fore(
        plan: &Plan,
        owner: &conduit_core::PlacementId,
        fore: &conduit_core::PortId,
        control: RunControl,
        maximum_items: u16,
    ) -> Result<Self, String> {
        if !verify_plan(plan) || !plan.activations.is_empty() || maximum_items == 0 {
            return Err("FaceInteraction ingress requires a sealed finite ordinary Plan".into());
        }
        let [fragment] = plan.fragments.as_slice() else {
            return Err("FaceInteraction ingress requires one local fragment".into());
        };
        let mut inputs = fragment
            .fore_ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input);
        let (Some(port), None) = (inputs.next(), inputs.next()) else {
            return Err("FaceInteraction ingress requires one exact input Fore".into());
        };
        if port.track != ConnectionTrack::Payload
            || &port.front_port_id != fore
            || port.gear_port_id.as_str() != "interaction"
            || &port.placement_id != owner
            || port.temporal != (PortTemporal::Flow { closes: true })
            || port.abnormal_kind.is_some()
            || port.selected_line.is_some()
            || port.item_capacity != 1
            || port.value_kind.as_str() != conduit_face::FACE_INTERACTION_VALUE_KIND
            || port.byte_capacity as usize != conduit_face::MAX_FACE_INTERACTION_BYTES
        {
            return Err("FaceInteraction ingress differs from the sealed local owner Fore".into());
        }
        Ok(Self {
            plan_id: plan.plan_id.clone(),
            fragment_id: None,
            port: port.clone(),
            maximum_items,
            control,
            initial: None,
            wait_timeout: None,
            state: Arc::new(Mutex::new(QueueState {
                slots: vec![Vec::with_capacity(port.byte_capacity as usize)],
                free: vec![0],
                queued: VecDeque::with_capacity(1),
                submitted: 0,
                kernel_admitted: 0,
                close_requested: false,
                kernel_closed: false,
                play_terminal: false,
                play_started: false,
                started_at: None,
                idle_stop: None,
            })),
        })
    }

    /// The owner supplies its current Face and Show and the selected interaction
    /// queue. Commit ledger custody before the queue can expose the interaction.
    pub fn submit_face_interaction(
        &self,
        ledger: &mut conduit_face::FaceInteractionLedger,
        face: &conduit_face::Face,
        show: &conduit_face::MaskShow,
        interaction: conduit_face::FaceInteraction,
    ) -> Result<BodyLiveForeAdmission, String> {
        if self.port.value_kind.as_str() != conduit_face::FACE_INTERACTION_VALUE_KIND {
            return Err("FaceInteraction requires its selected live Fore kind".into());
        }
        interaction
            .validate_against(face, show)
            .map_err(|refusal| format!("live Fore FaceInteraction: {refusal:?}"))?;
        match ledger.check_admit(&interaction) {
            Ok(()) => {}
            Err(conduit_face::FaceInteractionRefusal::QueuePressure) => {
                return Ok(BodyLiveForeAdmission::Full);
            }
            Err(refusal) => return Err(format!("live Fore FaceInteraction ledger: {refusal:?}")),
        }
        self.submit_with_admission(&interaction.encode(), || {
            ledger
                .admit(interaction)
                .map_err(|refusal| format!("live Fore FaceInteraction ledger: {refusal:?}"))
        })
    }

    /// Heap retained exclusively by the one-slot interaction queue. The
    /// caller accounts for its inline queue handle and shared RunControl.
    pub(crate) fn face_interaction_backing_bytes(&self) -> Option<usize> {
        use core::mem::size_of;
        let port = &self.port;
        if port.value_kind.as_str() != conduit_face::FACE_INTERACTION_VALUE_KIND
            || self.initial.is_some()
            || port.abnormal_kind.is_some()
            || port.selected_line.is_some()
        {
            return None;
        }
        let state = self.state.lock().ok()?;
        let [slot] = state.slots.as_slice() else {
            return None;
        };
        let contract_bytes = match &port.value_contract {
            Some(contract) if contract.constraints.capacity() == 0 => {
                contract.value_kind.0.capacity()
            }
            Some(_) => return None,
            None => 0,
        };
        [
            size_of::<Mutex<QueueState>>(),
            2 * size_of::<usize>(),
            state.slots.capacity().checked_mul(size_of::<Vec<u8>>())?,
            state.free.capacity().checked_mul(size_of::<usize>())?,
            state.queued.capacity().checked_mul(size_of::<usize>())?,
            slot.capacity(),
            self.plan_id.0.capacity(),
            port.front_port_id.0.capacity(),
            port.gear_port_id.0.capacity(),
            port.placement_id.0.capacity(),
            port.value_kind.0.capacity(),
            contract_bytes,
        ]
        .into_iter()
        .try_fold(0usize, usize::checked_add)
    }
}

#[cfg(test)]
mod tests;
