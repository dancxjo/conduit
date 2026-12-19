//! Prepare one exact local resident input without inventing other routes.
use super::*;

impl BodyLiveForeQueue {
    /// The Body runner still checks that every live input has exactly one
    /// funded queue when the complete set is prepared for the Play.
    pub(crate) fn for_resident_flow_plan(
        plan: &Plan,
        port: &PlannedForePort,
        control: RunControl,
        maximum_items: u16,
    ) -> Result<Self, String> {
        if !verify_plan(plan) || !plan.activations.is_empty() || maximum_items == 0 {
            return Err("live resident Fore requires a sealed finite ordinary Plan".into());
        }
        let [fragment] = plan.fragments.as_slice() else {
            return Err("live resident Fore requires one local fragment".into());
        };
        let capacity = usize::from(port.item_capacity);
        if !fragment.fore_ports.contains(port)
            || port.direction != PortDirection::Input
            || port.track != ConnectionTrack::Payload
            || port.temporal != (PortTemporal::Flow { closes: true })
            || port.selected_line.is_some()
            || port.abnormal_kind.is_some()
            || capacity == 0
            || capacity > MAX_LIVE_FORE_SLOTS
            || port.byte_capacity == 0
            || port.byte_capacity > 131_072
        {
            return Err("live resident Fore differs from its exact local Flow".into());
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
                slots: (0..capacity)
                    .map(|_| Vec::with_capacity(port.byte_capacity as usize))
                    .collect(),
                free: (0..capacity).collect(),
                queued: VecDeque::with_capacity(capacity),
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

    /// Heap retained by the queue. The caller funds the inline handle and RunControl.
    pub(crate) fn resident_flow_backing_bytes(&self) -> Option<usize> {
        use core::mem::size_of;
        let port = &self.port;
        if self.fragment_id.is_some()
            || self.initial.is_some()
            || port.abnormal_kind.is_some()
            || port.selected_line.is_some()
        {
            return None;
        }
        let state = self.state.lock().ok()?;
        let slot_bytes = state
            .slots
            .iter()
            .try_fold(0usize, |bytes, slot| bytes.checked_add(slot.capacity()))?;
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
            slot_bytes,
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
