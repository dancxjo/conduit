//! Hosted Sign publication and queries.
use super::*;
impl HostedSignLog {
    fn publish(
        &mut self,
        node: NodeId,
        port: Option<PortId>,
        request: Option<RequestId>,
        kind: KernelEventKind,
    ) -> Result<KernelEvent, SignError> {
        let charge =
            u32::try_from(size_of::<KernelEvent>()).map_err(|_| SignError::InvalidBudget)?;
        let item_pressure = usize::from(self.len) >= self.entries.len();
        let byte_pressure = !matches!(
            self.used_bytes.checked_add(charge),
            Some(used) if used <= self.byte_capacity
        );
        let eviction = if item_pressure || byte_pressure {
            Some(sign_retention::prepare_transient_eviction_iter(
                self.entries[..usize::from(self.len)]
                    .iter()
                    .map(|event| event.map(KernelEvent::from)),
                self.retention_gap,
                if item_pressure {
                    SignError::ItemCapacityExceeded
                } else {
                    SignError::ByteCapacityExceeded
                },
            )?)
        } else {
            None
        };
        let used_bytes = self.used_bytes - if eviction.is_some() { charge } else { 0 };
        if used_bytes
            .checked_add(charge)
            .filter(|used| *used <= self.byte_capacity)
            .is_none()
        {
            return Err(SignError::ByteCapacityExceeded);
        }
        let sequence = self.next_sequence;
        let next_sequence = sequence.checked_add(1).ok_or(SignError::SequenceOverflow)?;
        // All admission and sequence checks succeeded; commit eviction once.
        if let Some(eviction) = eviction {
            self.evict_transient(eviction, charge);
        }
        let event = KernelEvent {
            sequence,
            node,
            port,
            request,
            kind,
        };
        self.entries[usize::from(self.len)] = Some(event.into());
        self.len += 1;
        self.retained_items += u16::from(!transient_sign(kind));
        self.used_bytes += charge;
        self.next_sequence = next_sequence;
        Ok(event)
    }
}
impl SignSink for HostedSignLog {
    fn requires_canonical_debug_values(&self) -> bool {
        self.debug_observer.is_some() || self.routed.is_some()
    }

    fn observe_debug(&mut self, event: debug_observation::DebugRuntimeEvent<'_>) {
        if let Some(observer) = &mut self.debug_observer {
            observer.observe(event);
        }
    }

    fn item_capacity(&self) -> u16 {
        u16::try_from(self.entries.len()).unwrap_or(u16::MAX)
    }

    fn byte_capacity(&self) -> u32 {
        self.byte_capacity
    }

    fn len(&self) -> u16 {
        self.len
    }

    fn used_bytes(&self) -> u32 {
        self.used_bytes
    }

    fn ensure_capacity(&self, additional: u16) -> Result<(), SignError> {
        ensure_retained_sign_capacity(
            self.retained_items,
            self.item_capacity(),
            self.byte_capacity,
            additional,
        )?;
        ensure_sign_sequence_capacity(
            self.next_sequence,
            self.retention_gap,
            self.len,
            self.item_capacity(),
            self.byte_capacity,
            additional,
        )
    }

    fn routed_value_limit(&self) -> Option<u32> {
        self.routed.as_ref().map(|r| r.width)
    }

    fn record(
        &mut self,
        node: NodeId,
        port: Option<PortId>,
        request: Option<RequestId>,
        kind: KernelEventKind,
    ) -> Result<KernelEvent, SignError> {
        if kind == KernelEventKind::ValueRouted && self.routed.is_some() {
            return Err(SignError::InvalidBudget);
        }
        self.publish(node, port, request, kind)
    }

    fn record_routed(
        &mut self,
        node: NodeId,
        port: PortId,
        cord: CordId,
        track: scheduler::AssignedConnectionTrack,
        bytes: Option<&[u8]>,
    ) -> Result<KernelEvent, SignError> {
        let Some(width) = self.routed_value_limit() else {
            return self.publish(node, Some(port), None, KernelEventKind::ValueRouted);
        };
        let bytes = bytes
            .filter(|v| v.len() <= width as usize)
            .ok_or(SignError::InvalidBudget)?;
        let event = self.publish(node, Some(port), None, KernelEventKind::ValueRouted)?;
        self.routed
            .as_mut()
            .expect("attached before publication")
            .push(event, cord, track, bytes);
        Ok(event)
    }

    fn record_remote(
        &mut self,
        node: NodeId,
        port: PortId,
        kind: KernelEventKind,
        remote: RemoteLifecycleIdentity,
    ) -> Result<KernelEvent, SignError> {
        if kind == KernelEventKind::ValueRouted && self.routed.is_some() {
            return Err(SignError::InvalidBudget);
        }
        let charge =
            u32::try_from(size_of::<KernelEvent>()).map_err(|_| SignError::InvalidBudget)?;
        let remote_charge = u32::try_from(size_of::<RemoteLifecycleSign>())
            .map_err(|_| SignError::InvalidBudget)?;
        let item_pressure = usize::from(self.len) >= self.entries.len();
        let byte_pressure = !matches!(
            self.used_bytes.checked_add(charge),
            Some(used) if used <= self.byte_capacity
        );
        let eviction = if item_pressure || byte_pressure {
            Some(sign_retention::prepare_transient_eviction_iter(
                self.entries[..usize::from(self.len)]
                    .iter()
                    .map(|event| event.map(KernelEvent::from)),
                self.retention_gap,
                if item_pressure {
                    SignError::ItemCapacityExceeded
                } else {
                    SignError::ByteCapacityExceeded
                },
            )?)
        } else {
            None
        };
        let used_bytes = self.used_bytes - if eviction.is_some() { charge } else { 0 };
        if used_bytes
            .checked_add(charge)
            .filter(|used| *used <= self.byte_capacity)
            .is_none()
        {
            return Err(SignError::ByteCapacityExceeded);
        }
        self.ensure_remote_capacity(1)?;
        let sequence = self.next_sequence;
        let next_sequence = sequence.checked_add(1).ok_or(SignError::SequenceOverflow)?;
        // All admission and sequence checks succeeded; commit eviction once.
        if let Some(eviction) = eviction {
            self.evict_transient(eviction, charge);
        }
        let event = KernelEvent {
            sequence,
            node,
            port: Some(port),
            request: None,
            kind,
        };
        let index = usize::from(self.len);
        self.entries[index] = Some(event.into());
        self.remote_entries[usize::from(self.remote_len)] = Some(RemoteLifecycleSign {
            event_sequence: sequence,
            identity: remote,
        });
        self.len += 1;
        self.retained_items += u16::from(!transient_sign(kind));
        self.used_bytes += charge;
        self.remote_len += 1;
        self.remote_used_bytes += remote_charge;
        self.next_sequence = next_sequence;
        Ok(event)
    }

    fn ensure_remote_capacity(&self, additional: u16) -> Result<(), SignError> {
        if self
            .remote_len
            .checked_add(additional)
            .filter(|len| *len <= self.remote_item_capacity)
            .is_none()
        {
            return Err(SignError::RemoteItemCapacityExceeded);
        }
        let charge = u32::try_from(size_of::<RemoteLifecycleSign>())
            .map_err(|_| SignError::InvalidBudget)?
            .checked_mul(u32::from(additional))
            .ok_or(SignError::InvalidBudget)?;
        if self
            .remote_used_bytes
            .checked_add(charge)
            .filter(|used| *used <= self.remote_byte_capacity)
            .is_none()
        {
            return Err(SignError::RemoteByteCapacityExceeded);
        }
        Ok(())
    }
}

impl SignQuery for HostedSignLog {
    fn contains_kind(&self, kind: KernelEventKind) -> bool {
        self.events().any(|event| event.kind == kind)
    }

    fn remote_identity(&self, event_sequence: u32) -> Option<RemoteLifecycleIdentity> {
        self.remote_entries[..usize::from(self.remote_len)]
            .iter()
            .copied()
            .flatten()
            .find(|entry| entry.event_sequence == event_sequence)
            .map(|entry| entry.identity)
    }

    fn retention_gap(&self) -> Option<SignRetentionGap> {
        self.retention_gap
    }
}
