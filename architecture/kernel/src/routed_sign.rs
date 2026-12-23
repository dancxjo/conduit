//! Optional, caller-funded custody for the existing ValueRouted Signs.
//! One slot per possible retained Sign. The log evicts the oldest transient
//! event first, so a retained route cannot have N newer events in an N-item
//! log. Pinned events only shorten that window. Read through live events only.
use super::*;
use scheduler::AssignedConnectionTrack;

#[derive(Clone, Copy, Default)]
pub struct RoutedSlot(Option<(u32, CordId, AssignedConnectionTrack, usize)>);

#[derive(Debug, PartialEq, Eq)]
pub struct RoutedValue<'a> {
    pub event: KernelEvent,
    pub cord: CordId,
    pub track: AssignedConnectionTrack,
    pub bytes: &'a [u8],
}

pub struct RoutedSignLog<'a, L> {
    inner: L,
    slots: &'a mut [RoutedSlot],
    bytes: &'a mut [u8],
    width: u32,
}

impl<'a, L: SignSink> RoutedSignLog<'a, L> {
    /// Both slices are dedicated for the entire Play. Refuse partial or
    /// unaccounted storage and logs with a history we cannot reconstruct.
    pub fn new(
        inner: L,
        slots: &'a mut [RoutedSlot],
        bytes: &'a mut [u8],
        width: u32,
    ) -> Result<Self, SignError> {
        let count = inner.item_capacity();
        let extent = u32::from(count)
            .checked_mul(width)
            .and_then(|n| usize::try_from(n).ok());
        if count == 0
            || !inner.is_empty()
            || slots.len() != usize::from(count)
            || extent != Some(bytes.len())
        {
            return Err(SignError::InvalidBudget);
        }
        slots.fill(RoutedSlot::default());
        Ok(Self {
            inner,
            slots,
            bytes,
            width,
        })
    }
    pub fn log(&self) -> &L {
        &self.inner
    }
    fn index(&self, sequence: u32) -> usize {
        (sequence % self.slots.len() as u32) as usize
    }
    fn lookup(&self, event: KernelEvent) -> Option<RoutedValue<'_>> {
        let i = self.index(event.sequence);
        let (sequence, cord, track, len) = self.slots[i].0?;
        if event.sequence != sequence || event.kind != KernelEventKind::ValueRouted {
            return None;
        }
        let start = i * self.width as usize;
        Some(RoutedValue {
            event,
            cord,
            track,
            bytes: &self.bytes[start..start + len],
        })
    }
}

impl<const N: usize> RoutedSignLog<'_, FixedSignLog<N>> {
    pub fn values(&self) -> impl Iterator<Item = RoutedValue<'_>> {
        self.inner.events().filter_map(|event| self.lookup(event))
    }
}
#[cfg(feature = "alloc")]
impl RoutedSignLog<'_, HostedSignLog> {
    pub fn values(&self) -> impl Iterator<Item = RoutedValue<'_>> {
        self.inner.events().filter_map(|event| self.lookup(event))
    }
}

impl<L: SignSink> SignSink for RoutedSignLog<'_, L> {
    fn item_capacity(&self) -> u16 {
        self.inner.item_capacity()
    }
    fn byte_capacity(&self) -> u32 {
        self.inner.byte_capacity()
    }
    fn len(&self) -> u16 {
        self.inner.len()
    }
    fn used_bytes(&self) -> u32 {
        self.inner.used_bytes()
    }
    fn ensure_capacity(&self, n: u16) -> Result<(), SignError> {
        self.inner.ensure_capacity(n)
    }
    fn ensure_remote_capacity(&self, n: u16) -> Result<(), SignError> {
        self.inner.ensure_remote_capacity(n)
    }
    fn routed_value_limit(&self) -> Option<u32> {
        Some(self.width)
    }
    fn record(
        &mut self,
        node: NodeId,
        port: Option<PortId>,
        request: Option<RequestId>,
        kind: KernelEventKind,
    ) -> Result<KernelEvent, SignError> {
        if kind == KernelEventKind::ValueRouted {
            return Err(SignError::InvalidBudget);
        }
        self.inner.record(node, port, request, kind)
    }
    fn record_remote(
        &mut self,
        node: NodeId,
        port: PortId,
        kind: KernelEventKind,
        remote: RemoteLifecycleIdentity,
    ) -> Result<KernelEvent, SignError> {
        if kind == KernelEventKind::ValueRouted {
            return Err(SignError::InvalidBudget);
        }
        self.inner.record_remote(node, port, kind, remote)
    }
    fn record_routed(
        &mut self,
        node: NodeId,
        port: PortId,
        cord: CordId,
        track: AssignedConnectionTrack,
        bytes: Option<&[u8]>,
    ) -> Result<KernelEvent, SignError> {
        let bytes = bytes
            .filter(|b| b.len() <= self.width as usize)
            .ok_or(SignError::InvalidBudget)?;
        let event = self
            .inner
            .record_routed(node, port, cord, track, Some(bytes))?;
        let i = self.index(event.sequence);
        let start = i * self.width as usize;
        self.bytes[start..start + bytes.len()].copy_from_slice(bytes);
        self.slots[i] = RoutedSlot(Some((event.sequence, cord, track, bytes.len())));
        Ok(event)
    }
    fn observe_debug(&mut self, event: debug_observation::DebugRuntimeEvent<'_>) {
        self.inner.observe_debug(event)
    }
}
impl<L: SignQuery> SignQuery for RoutedSignLog<'_, L> {
    fn contains_kind(&self, kind: KernelEventKind) -> bool {
        self.inner.contains_kind(kind)
    }
    fn remote_identity(&self, sequence: u32) -> Option<RemoteLifecycleIdentity> {
        self.inner.remote_identity(sequence)
    }
    fn retention_gap(&self) -> Option<SignRetentionGap> {
        self.inner.retention_gap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CHARGE: u32 = core::mem::size_of::<KernelEvent>() as u32;
    #[test]
    fn incomplete_storage_and_missing_or_oversize_values_refuse_before_publication() {
        let log = || FixedSignLog::<2>::new(2 * CHARGE).unwrap();
        let mut slots = [RoutedSlot::default(); 2];
        let mut arena = [0; 4];
        assert!(RoutedSignLog::new(log(), &mut slots[..1], &mut arena, 2).is_err());
        assert!(RoutedSignLog::new(log(), &mut slots, &mut arena[..3], 2).is_err());
        assert!(RoutedSignLog::new(log(), &mut slots, &mut arena, u32::MAX).is_err());
        let mut sink = RoutedSignLog::new(log(), &mut slots, &mut arena, 2).unwrap();
        for bytes in [None, Some(&b"abc"[..])] {
            assert_eq!(
                sink.record_routed(
                    NodeId(1),
                    PortId(2),
                    CordId(3),
                    AssignedConnectionTrack::Payload,
                    bytes
                ),
                Err(SignError::InvalidBudget)
            );
        }
        assert!(sink.is_empty());
        assert_eq!(sink.values().count(), 0);
    }

    #[test]
    fn pinned_sign_and_byte_pressure_cannot_resurrect_overwritten_values() {
        let mut slots = [RoutedSlot::default(); 4];
        let mut arena = [0; 8];
        let mut sink = RoutedSignLog::new(
            FixedSignLog::<4>::new(3 * CHARGE).unwrap(),
            &mut slots,
            &mut arena,
            2,
        )
        .unwrap();
        sink.record(NodeId(0), None, None, KernelEventKind::BackCompleted)
            .unwrap();
        for n in 0..32u8 {
            let event = sink
                .record_routed(
                    NodeId(1),
                    PortId(2),
                    CordId(n.into()),
                    AssignedConnectionTrack::Payload,
                    Some(&[n]),
                )
                .unwrap();
            let mut live = sink.values();
            if n > 0 {
                let previous = live.next().unwrap();
                assert_eq!(previous.bytes, &[n - 1]);
                assert_eq!(previous.event.sequence + 1, event.sequence);
            }
            let last = live.next().unwrap();
            assert_eq!(last.event, event);
            assert_eq!(last.bytes, &[n]);
            assert_eq!(last.cord, CordId(n.into()));
            assert!(live.next().is_none());
        }
        assert_eq!(sink.retention_gap().unwrap().entries, 30);
        assert!(sink.contains_kind(KernelEventKind::BackCompleted));
    }

    #[cfg(feature = "alloc")]
    #[test]
    fn hosted_pressure_preserves_pinned_evidence_and_reuses_exact_storage() {
        let mut slots = [RoutedSlot::default(); 2];
        let mut bytes = [0u8; 8];
        let log = HostedSignLog::new(2, 2 * CHARGE).unwrap();
        let capacity = log.allocation_capacity();
        let mut sink = RoutedSignLog::new(log, &mut slots, &mut bytes, 4).unwrap();
        for value in [b"long".as_slice(), b"x", b""] {
            sink.record_routed(
                NodeId(0),
                PortId(1),
                CordId(2),
                AssignedConnectionTrack::Payload,
                Some(value),
            )
            .unwrap();
            assert_eq!(sink.values().last().unwrap().bytes, value);
        }
        for node in 0..2 {
            sink.record(NodeId(node), None, None, KernelEventKind::BackCompleted)
                .unwrap();
        }
        assert!(sink
            .record_routed(
                NodeId(0),
                PortId(1),
                CordId(2),
                AssignedConnectionTrack::Payload,
                Some(b"late")
            )
            .is_err());
        assert_eq!(sink.values().count(), 0);
        assert_eq!(sink.log().allocation_capacity(), capacity);
        assert_eq!(sink.retention_gap().unwrap().entries, 3);
    }
}
