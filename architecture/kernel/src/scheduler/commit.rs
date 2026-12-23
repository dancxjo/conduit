//! Preflight may refuse without mutation. A failure during publication retires the invocation.
use super::*;

impl<
        D,
        S,
        E,
        const NODES: usize,
        const CORDS: usize,
        const PORTS: usize,
        const QUEUE_SLOTS: usize,
        const ROUTE_SLOTS: usize,
        const ROUTE_TARGETS: usize,
        const HOST_BINDING_SLOTS: usize,
        const PENDING_REQUESTS: usize,
    >
    FixedScheduler<
        D,
        S,
        E,
        NODES,
        CORDS,
        PORTS,
        QUEUE_SLOTS,
        ROUTE_SLOTS,
        ROUTE_TARGETS,
        HOST_BINDING_SLOTS,
        PENDING_REQUESTS,
    >
where
    D: StepBack<PORTS>,
    S: ValueStorage,
    E: SignSink,
{
    pub(super) fn commit(
        &mut self,
        node: usize,
        staged: StagedStep<PORTS>,
    ) -> Result<(), SchedulerError> {
        let mut retained_values = [None; PORTS];
        for (port, retained) in staged.retained_inputs.iter().copied().enumerate() {
            if retained {
                let cord = self.node_specs[node].input_cords[port]
                    .ok_or(SchedulerError::InvalidPortAccess)?;
                retained_values[port] = self.peek(usize::from(cord.0))?;
            }
        }
        let admitted_host_request = self.preflight_step(node, &staged, &retained_values)?;

        let result = self.publish_step(node, staged, retained_values, admitted_host_request);
        if result.is_err() {
            self.abort_commit();
        }
        result
    }

    fn publish_step(
        &mut self,
        node: usize,
        staged: StagedStep<PORTS>,
        retained_values: [Option<ValueRef>; PORTS],
        admitted_host_request: Option<HostCallBinding>,
    ) -> Result<(), SchedulerError> {
        let StagedStep {
            consumed,
            retained_inputs,
            consumed_closed,
            outputs,
            discards,
            consumed_host_completion,
            host_request,
            host_cancellation,
        } = staged;
        if let Some(request) = host_cancellation {
            let slot = self
                .indexed_host_slot(node)
                .ok_or(SchedulerError::HostCallCancellationRejected)?;
            let pending = self.pending_host_calls[slot]
                .as_mut()
                .filter(|pending| {
                    usize::from(pending.request.node.0) == node
                        && pending.request.request == request
                })
                .ok_or(SchedulerError::HostCallCancellationRejected)?;
            pending.cancellation_requested = true;
            self.cancellation_search_start = self.cancellation_search_start.min(slot);
            self.undispatched_cancellation_count += 1;
            self.signs.record(
                NodeId(as_u16(node)?),
                None,
                Some(request),
                KernelEventKind::HostCallCancellationRequested,
            )?;
        }

        for (port, consumed) in consumed_closed.iter().copied().enumerate() {
            if consumed {
                let cord = self.node_specs[node].input_cords[port]
                    .ok_or(SchedulerError::InvalidPortAccess)?;
                let kind = if self.cords[usize::from(cord.0)].producer_abnormal {
                    KernelEventKind::InputAbnormal
                } else {
                    KernelEventKind::InputClosed
                };
                self.signs.record(
                    NodeId(as_u16(node)?),
                    Some(PortId(as_u16(port)?)),
                    None,
                    kind,
                )?;
                self.terminal_inputs_consumed[node][port] = true;
            }
        }

        let mut consumed_values = [None; PORTS];
        for (port, consume) in consumed.iter().copied().enumerate() {
            if !consume {
                continue;
            }
            let cord =
                self.node_specs[node].input_cords[port].ok_or(SchedulerError::InvalidPortAccess)?;
            let value = self.pop(usize::from(cord.0))?;
            consumed_values[port] = Some(value);
            let spec = self.cord_specs[usize::from(cord.0)];
            if let Some((source_node, _)) = spec.source_local() {
                self.set_ready(usize::from(source_node.0), true);
            }
            self.signs.record(
                NodeId(as_u16(node)?),
                Some(PortId(as_u16(port)?)),
                None,
                KernelEventKind::ValueConsumed,
            )?;
            #[cfg(feature = "alloc")]
            let observed = native_region::observed_bytes(
                &self.values,
                value,
                self.native_input_ports[node] == Some(PortId(as_u16(port)?))
                    || self.has_compact_f32_input(node, port),
            )?;
            #[cfg(not(feature = "alloc"))]
            let observed = Some(self.values.get(value)?);
            self.signs.observe_debug(DebugRuntimeEvent {
                node: NodeId(as_u16(node)?),
                port: Some(PortId(as_u16(port)?)),
                cord: Some(cord),
                kind: DebugEventKind::ValueReceived,
                type_identity: None,
                value: observed,
                fault_code: None,
            });
        }

        let (consumed_host_input, consumed_host_value) = if consumed_host_completion {
            let slot = self
                .indexed_host_slot(node)
                .filter(|slot| {
                    self.pending_host_calls[*slot].is_some_and(|pending| {
                        usize::from(pending.request.node.0) == node && pending.completion.is_some()
                    })
                })
                .ok_or(SchedulerError::InvalidHostCallAccess)?;
            #[cfg(test)]
            {
                let mut counts = self.scan_counts.get();
                counts.consumed_completion_slots += 1;
                self.scan_counts.set(counts);
            }
            let pending = self.pending_host_calls[slot]
                .take()
                .ok_or(SchedulerError::InvalidHostCallAccess)?;
            self.pending_host_count -= 1;
            self.host_slot_search_start = self.host_slot_search_start.min(slot);
            self.pending_host_slots[node] = None;
            let retains_input = self.drivers[node]
                .retains_host_call_input(pending.request.request, pending.request.input.value);
            let completion = pending
                .completion
                .ok_or(SchedulerError::InvalidHostCallAccess)?;
            (
                (pending.owns_input
                    && !retains_input
                    && completion.output.map(|output| output.value)
                        != Some(pending.request.input.value))
                .then_some(pending.request.input.value),
                completion.output.map(|output| output.value),
            )
        } else {
            (None, None)
        };

        let mut handled = [None; PORTS];
        for value in outputs.iter().copied().flatten() {
            if handled.iter().flatten().any(|handled| *handled == value) {
                continue;
            }
            let consumed_references = consumed_values
                .iter()
                .flatten()
                .filter(|candidate| **candidate == value)
                .count()
                + usize::from(consumed_host_value == Some(value));
            let base_references = consumed_references.max(1);
            let target_references =
                self.step_target_count(node, &outputs, host_request, &retained_values, value)?;
            if target_references > base_references {
                for _ in 0..(target_references - base_references) {
                    self.values.retain(value)?;
                }
            } else {
                for _ in 0..(base_references - target_references) {
                    self.values.release(value)?;
                }
            }
            let slot = handled
                .iter_mut()
                .find(|slot| slot.is_none())
                .ok_or(SchedulerError::InvalidPortAccess)?;
            *slot = Some(value);
        }
        if let Some((_, _, input)) = host_request {
            let value = input.value;
            if !outputs.iter().flatten().any(|output| *output == value) {
                let consumed_references = consumed_values
                    .iter()
                    .flatten()
                    .filter(|candidate| **candidate == value)
                    .count()
                    + usize::from(consumed_host_value == Some(value));
                // Reusing the completed call's input transfers its pinned
                // reference. Only a fresh borrow needs another reference.
                if consumed_references == 0
                    && consumed_host_input != Some(value)
                    && retained_values
                        .iter()
                        .flatten()
                        .any(|retained| *retained == value)
                {
                    // The cord keeps its reference while the admitted Host Call
                    // owns one additional pinned reference until completion.
                    self.values.retain(value)?;
                }
                let base_references = consumed_references.max(1);
                if base_references > 1 {
                    for _ in 0..(base_references - 1) {
                        self.values.release(value)?;
                    }
                }
            }
        }
        for (port, value) in consumed_values.iter().copied().enumerate() {
            let Some(value) = value else {
                continue;
            };
            if !outputs.iter().flatten().any(|output| *output == value)
                && host_request.map(|request| request.2.value) != Some(value)
                && !retained_inputs[port]
            {
                self.values.release(value)?;
            }
        }
        if let Some(value) = consumed_host_value {
            if !outputs.iter().flatten().any(|output| *output == value)
                && host_request.map(|request| request.2.value) != Some(value)
            {
                self.values.release(value)?;
            }
        }
        if let Some(value) = consumed_host_input {
            if consumed_host_value != Some(value)
                && host_request.map(|request| request.2.value) != Some(value)
            {
                self.values.release(value)?;
            }
        }

        if let (Some((request, call, input)), Some(binding)) = (host_request, admitted_host_request)
        {
            let slot = self.find_free_host_slot()?;
            // One pending request per u16 node permits 65,536 distinct slots.
            let indexed_slot = host_call_index::encode_slot(slot)?;
            self.pending_host_calls[slot] = Some(PendingHostCall {
                request: HostCallRequest {
                    node: NodeId(as_u16(node)?),
                    request,
                    call,
                    input,
                },
                owns_input: binding.maximum_input_bytes > 0
                    || consumed_values
                        .iter()
                        .chain(retained_values.iter())
                        .flatten()
                        .any(|value| *value == input.value)
                    || consumed_host_value == Some(input.value),
                maximum_output_bytes: binding.maximum_output_bytes,
                dispatched: false,
                cancellation_requested: false,
                cancellation_dispatched: false,
                completion: None,
            });
            self.host_slot_search_start = slot + 1;
            self.pending_host_slots[node] = Some(indexed_slot);
            self.pending_host_count += 1;
            self.undispatched_host_count += 1;
            self.last_host_request[node] = Some(request);
            self.signs.record(
                NodeId(as_u16(node)?),
                None,
                Some(request),
                KernelEventKind::HostCallRequested,
            )?;
        }

        for discard in discards.iter().copied().flatten() {
            self.values.release(discard)?;
        }

        for (port, value) in outputs.iter().copied().enumerate() {
            let Some(value) = value else {
                continue;
            };
            let targets = self
                .routes
                .route(NodeId(as_u16(node)?), PortId(as_u16(port)?))?;
            let targets = targets.collect_targets::<ROUTE_TARGETS>()?;
            for target in targets.iter() {
                if self.cord_specs[usize::from(target.cord.0)].track
                    != AssignedConnectionTrack::Payload
                {
                    continue;
                }
                if let Some(superseded) = self.push(usize::from(target.cord.0), value)? {
                    self.release_coalesced_payload(NodeId(as_u16(node)?), target.cord, superseded)?;
                }
                if let CordEndpoint::Local { node, .. } = target.sink {
                    self.set_ready(usize::from(node.0), true);
                }
                // Sign-only profiles publish before optional debugger reads, as before.
                let capture = self.signs.routed_value_limit().is_some();
                if !capture {
                    self.signs.record(
                        NodeId(as_u16(node)?),
                        Some(PortId(as_u16(port)?)),
                        None,
                        KernelEventKind::ValueRouted,
                    )?;
                }
                #[cfg(feature = "alloc")]
                let observed = native_region::observed_bytes(
                    &self.values,
                    value,
                    self.native_output_ports[node] == Some(PortId(as_u16(port)?))
                        || self
                            .compact_f32_output_binding(node)
                            .is_some_and(|(p, _)| usize::from(p.0) == port),
                )?;
                #[cfg(not(feature = "alloc"))]
                let observed = Some(self.values.get(value)?);
                if capture {
                    self.signs.record_routed(
                        NodeId(as_u16(node)?),
                        PortId(as_u16(port)?),
                        target.cord,
                        AssignedConnectionTrack::Payload,
                        observed,
                    )?;
                }
                self.signs.observe_debug(DebugRuntimeEvent {
                    node: NodeId(as_u16(node)?),
                    port: Some(PortId(as_u16(port)?)),
                    cord: Some(target.cord),
                    kind: DebugEventKind::ValueSent,
                    type_identity: None,
                    value: observed,
                    fault_code: None,
                });
            }
        }
        Ok(())
    }
}
