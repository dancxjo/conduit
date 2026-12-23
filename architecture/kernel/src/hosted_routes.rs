//! One bounded slot per possible live route. Global Sign sequence numbers
//! have gaps when confirmed remote deliveries retire, so advance only for
//! actual routes. Transient eviction always removes the oldest live route first.
use super::*;
use alloc::vec::Vec;
use routed_sign::RoutedValue;
use scheduler::AssignedConnectionTrack;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    event: KernelEvent,
    cord: CordId,
    track: AssignedConnectionTrack,
    len: usize,
}

#[derive(Clone, PartialEq, Eq)]
pub struct HostedRoutedHistory {
    slots: Vec<Option<Entry>>,
    arena: Vec<u8>,
    pub(super) width: u32,
    head: usize,
    count: usize,
}

impl HostedRoutedHistory {
    pub(super) fn charge(&self) -> usize {
        self.slots.capacity() * size_of::<Option<Entry>>() + self.arena.capacity()
    }
    pub(super) fn evict(&mut self, sequence: u32) {
        let retired = self.slots[self.head].take().expect("live routed Sign");
        debug_assert_eq!(retired.event.sequence, sequence);
        self.head = (self.head + 1) % self.slots.len();
        self.count -= 1;
    }
    pub(super) fn push(
        &mut self,
        event: KernelEvent,
        cord: CordId,
        track: AssignedConnectionTrack,
        bytes: &[u8],
    ) {
        debug_assert!(self.count < self.slots.len());
        let i = (self.head + self.count) % self.slots.len();
        let start = i * self.width as usize;
        self.arena[start..start + bytes.len()].copy_from_slice(bytes);
        self.slots[i] = Some(Entry {
            event,
            cord,
            track,
            len: bytes.len(),
        });
        self.count += 1;
    }
}

impl HostedSignLog {
    /// Additional retained backing, independent of existing Sign storage.
    pub fn routed_storage_bytes(items: u16, width: u32) -> Option<usize> {
        (width as usize)
            .checked_add(size_of::<Option<Entry>>())?
            .checked_mul(items as usize)
    }

    /// Preparation only. A failed reservation leaves the original log intact.
    pub fn prepare_routed_values(
        &mut self,
        width: u32,
        maximum_bytes: usize,
    ) -> Result<(), SignError> {
        let items = self.item_capacity();
        let charge = Self::routed_storage_bytes(items, width).ok_or(SignError::InvalidBudget)?;
        if self.next_sequence != 0 || self.routed.is_some() || charge > maximum_bytes {
            return Err(SignError::InvalidBudget);
        }
        let mut slots = Vec::new();
        let mut arena = Vec::new();
        let extent = items as usize * width as usize;
        slots
            .try_reserve_exact(items as usize)
            .map_err(|_| SignError::InvalidBudget)?;
        arena
            .try_reserve_exact(extent)
            .map_err(|_| SignError::InvalidBudget)?;
        slots.resize(items as usize, None);
        arena.resize(extent, 0);
        let routes = HostedRoutedHistory {
            slots,
            arena,
            width,
            head: 0,
            count: 0,
        };
        if routes.charge() > maximum_bytes {
            return Err(SignError::InvalidBudget);
        }
        self.routed = Some(routes);
        Ok(())
    }

    /// Move the admitted backing into the retired execution report.
    pub fn into_routed_history(self) -> Option<HostedRoutedHistory> {
        self.routed
    }

    pub fn routed_values(&self) -> impl Iterator<Item = RoutedValue<'_>> {
        self.routed.iter().flat_map(HostedRoutedHistory::values)
    }
}
impl core::fmt::Debug for HostedRoutedHistory {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("HostedRoutedHistory")
            .field("live_routes", &self.count)
            .field("reserved_bytes", &self.charge())
            .finish_non_exhaustive()
    }
}
impl HostedRoutedHistory {
    /// Expose only exact live records. Never return an evicted slot or unused tail.
    pub fn values(&self) -> impl ExactSizeIterator<Item = RoutedValue<'_>> {
        (0..self.count).map(move |offset| {
            let index = (self.head + offset) % self.slots.len();
            let entry = self.slots[index].expect("retained route");
            let start = index * self.width as usize;
            RoutedValue {
                event: entry.event,
                cord: entry.cord,
                track: entry.track,
                bytes: &self.arena[start..start + entry.len],
            }
        })
    }
    pub fn reserved_bytes(&self) -> usize {
        self.charge()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CHARGE: u32 = size_of::<KernelEvent>() as u32;
    fn route(log: &mut HostedSignLog, n: u8) -> Result<KernelEvent, SignError> {
        log.record_routed(
            NodeId(1),
            PortId(2),
            CordId(n.into()),
            AssignedConnectionTrack::Payload,
            Some(&[n]),
        )
    }
    #[test]
    fn short_budget_and_missing_content_refuse_without_publishing() {
        let mut log = HostedSignLog::new(3, 3 * CHARGE).unwrap();
        let before = log.reserved_storage_bytes();
        let amount = HostedSignLog::routed_storage_bytes(3, 1).unwrap();
        assert_eq!(
            log.prepare_routed_values(1, amount - 1),
            Err(SignError::InvalidBudget)
        );
        assert_eq!(log.reserved_storage_bytes(), before);
        assert_eq!(log.routed_value_limit(), None);
        assert!(!log.requires_canonical_debug_values());
        log.prepare_routed_values(1, amount).unwrap();
        assert!(log.requires_canonical_debug_values());
        assert_eq!(log.reserved_storage_bytes(), before + amount);
        assert!(log.prepare_routed_values(1, amount).is_err());
        for bytes in [None, Some(&[1, 2][..])] {
            assert!(log
                .record_routed(
                    NodeId(1),
                    PortId(2),
                    CordId(0),
                    AssignedConnectionTrack::Payload,
                    bytes
                )
                .is_err());
        }
        assert!(log
            .record(
                NodeId(1),
                Some(PortId(2)),
                None,
                KernelEventKind::ValueRouted
            )
            .is_err());
        assert!(log.is_empty());
        assert_eq!(route(&mut log, 1).unwrap().sequence, 0);
    }
    #[test]
    fn remote_retirement_gaps_and_transient_eviction_preserve_exact_live_values() {
        let mut log = HostedSignLog::new_with_remote_storage(
            4,
            4 * CHARGE,
            4,
            remote_sign_storage_bytes(4).unwrap(),
        )
        .unwrap();
        log.prepare_routed_values(1, HostedSignLog::routed_storage_bytes(4, 1).unwrap())
            .unwrap();
        let before = log.reserved_storage_bytes();
        let first = route(&mut log, 0).unwrap();
        for sequence in 0..3 {
            let id = RemoteLifecycleIdentity {
                endpoint: RemoteEndpointId(1),
                cord: CordId(9),
                direction: RemoteCordDirection::Egress,
                sequence,
            };
            log.record_remote(
                NodeId(0),
                PortId(0),
                KernelEventKind::RemoteValueDelivered,
                id,
            )
            .unwrap();
            confirmed_delivery_signs::retire_payload_signs(
                &mut log,
                id.endpoint,
                id.cord,
                id.direction,
                sequence + 1,
            )
            .unwrap();
        }
        assert_eq!(route(&mut log, 1).unwrap().sequence, first.sequence + 4);
        assert_eq!(log.routed_values().next().unwrap().bytes, &[0]);
        log.record(NodeId(0), None, None, KernelEventKind::BackCompleted)
            .unwrap();
        for n in 2..32 {
            route(&mut log, n).unwrap();
            let mut live = log.routed_values();
            for expected in n - 2..=n {
                let value = live.next().unwrap();
                assert_eq!(value.cord, CordId(expected.into()));
                assert_eq!(value.bytes, &[expected]);
            }
            assert!(live.next().is_none());
        }
        assert_eq!(log.reserved_storage_bytes(), before);
    }
}
