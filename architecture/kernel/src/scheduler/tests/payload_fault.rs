//! Inject refusal after capacity preflight at every payload recipient.
use super::*;
use crate::{KernelEvent, RemoteLifecycleIdentity, SignError, StorageError};
use core::cell::Cell;

struct Signs<'a> {
    log: FixedSignLog<32>,
    routed: &'a Cell<u16>,
    fail_at: u16,
}
impl SignSink for Signs<'_> {
    fn item_capacity(&self) -> u16 {
        self.log.item_capacity()
    }
    fn byte_capacity(&self) -> u32 {
        self.log.byte_capacity()
    }
    fn used_bytes(&self) -> u32 {
        self.log.used_bytes()
    }
    fn len(&self) -> u16 {
        self.log.len()
    }
    fn ensure_remote_capacity(&self, n: u16) -> Result<(), SignError> {
        self.log.ensure_remote_capacity(n)
    }
    fn record_remote(
        &mut self,
        node: NodeId,
        port: PortId,
        kind: KernelEventKind,
        remote: RemoteLifecycleIdentity,
    ) -> Result<KernelEvent, SignError> {
        self.log.record_remote(node, port, kind, remote)
    }
    fn record(
        &mut self,
        node: NodeId,
        port: Option<PortId>,
        request: Option<RequestId>,
        kind: KernelEventKind,
    ) -> Result<KernelEvent, SignError> {
        if kind == KernelEventKind::ValueRouted {
            self.routed.set(self.routed.get() + 1);
            if self.routed.get() == self.fail_at {
                return Err(SignError::SequenceOverflow);
            }
        }
        self.log.record(node, port, request, kind)
    }
}
struct Store<'a> {
    inner: FixedValueStore<2, 8>,
    routed: &'a Cell<u16>,
    fail_at: u16,
}
impl ValueStorage for Store<'_> {
    fn item_capacity(&self) -> u16 {
        self.inner.item_capacity()
    }
    fn byte_capacity(&self) -> u32 {
        self.inner.byte_capacity()
    }
    fn used_items(&self) -> u16 {
        self.inner.used_items()
    }
    fn used_bytes(&self) -> u32 {
        self.inner.used_bytes()
    }
    fn store(&mut self, bytes: &[u8]) -> Result<ValueRef, StorageError> {
        self.inner.store(bytes)
    }
    fn get(&self, value: ValueRef) -> Result<&[u8], StorageError> {
        if self.routed.get() == self.fail_at {
            return Err(StorageError::StaleReference);
        }
        self.inner.get(value)
    }
    fn reference_count(&self, value: ValueRef) -> Result<u16, StorageError> {
        self.inner.reference_count(value)
    }
    fn retain(&mut self, value: ValueRef) -> Result<(), StorageError> {
        self.inner.retain(value)
    }
    fn release(&mut self, value: ValueRef) -> Result<(), StorageError> {
        self.inner.release(value)
    }
    fn clear(&mut self) {
        self.inner.clear();
    }
}

#[derive(Clone, Copy, Default)]
struct Back {
    cancelled: u8,
    committed: u8,
}
impl StepBack<PORTS> for Back {
    fn prepared_output(&self, _: PortId) -> Option<&[u8]> {
        Some(b"x")
    }
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        io.send_prepared(PortId(0), 1).unwrap();
        StepOutcome::Progress
    }
    fn step_committed(&mut self) {
        self.committed += 1
    }
    fn cancel(&mut self) {
        self.cancelled += 1
    }
}
type Fanout<'a> = FixedScheduler<Back, Store<'a>, Signs<'a>, 4, 3, PORTS, 3, 8, 3>;
fn fixture(routed: &Cell<u16>, sign: u16, read: u16) -> Fanout<'_> {
    let mut routes = FixedRoutes::new(PORTS as u16);
    let targets = core::array::from_fn::<_, 3, _>(|i| RouteTarget {
        cord: CordId(i as u16),
        sink: crate::CordEndpoint::local(NodeId((i + 1) as u16), PortId(0)),
    });
    routes
        .install(
            NodeId(0),
            PortId(0),
            RouteRange { start: 0, len: 3 },
            &targets,
        )
        .unwrap();
    routes.seal().unwrap();
    Fanout::new(
        core::array::from_fn(|i| {
            node([
                if i == 0 {
                    None
                } else {
                    Some(CordId((i - 1) as u16))
                },
                None,
            ])
        }),
        core::array::from_fn(|i| {
            CordSpec::local(
                CordId(i as u16),
                (NodeId(0), PortId(0)),
                (NodeId((i + 1) as u16), PortId(0)),
                CordCapacity {
                    slot_start: i as u16,
                    item_capacity: 1,
                    byte_capacity: 8,
                    pressure_policy: Default::default(),
                },
            )
        }),
        routes,
        [Back::default(); 4],
        Store {
            inner: FixedValueStore::new(16).unwrap(),
            routed,
            fail_at: read,
        },
        Signs {
            log: FixedSignLog::new(32 * core::mem::size_of::<KernelEvent>() as u32).unwrap(),
            routed,
            fail_at: sign,
        },
    )
    .unwrap()
}
#[test]
fn failure_after_each_payload_push_cannot_leave_unowned_references() {
    for route in 1..=3 {
        for sign in [true, false] {
            let routed = Cell::new(0);
            let mut kernel = if sign {
                fixture(&routed, route, 4)
            } else {
                fixture(&routed, 4, route)
            };
            let expected = if sign {
                SchedulerError::Sign(SignError::SequenceOverflow)
            } else {
                SchedulerError::Storage(StorageError::StaleReference)
            };
            assert_eq!(kernel.step(), Err(expected));
            assert_eq!(routed.get(), route);
            assert_eq!(
                kernel.values().used_items(),
                0,
                "route={route} queued={} references={:?}",
                kernel.queue_slots.iter().flatten().count(),
                kernel.queue_slots[0].map(|v| kernel.values().reference_count(v))
            );
            assert_eq!(kernel.values().used_bytes(), 0);
            assert!(!kernel.has_ready_work());
            assert!(kernel.queue_slots.iter().all(Option::is_none));
            assert!(kernel
                .cords
                .iter()
                .all(|c| c.len == 0 && c.queued_bytes == 0));
            assert_eq!(kernel.step(), Ok(SchedulerStatus::Cancelled));
            kernel.cancel().unwrap();
            let retired = kernel
                .try_retire()
                .unwrap_or_else(|_| panic!("must retire"));
            assert!(retired.commit_faulted);
            assert!(retired
                .drivers
                .iter()
                .all(|d| d.cancelled == 1 && d.committed == 0));
        }
    }
}

#[cfg(feature = "alloc")]
mod rearm {
    use super::*;
    use crate::scheduler::prepared_session::{
        PreparedKernelSession, ReusableStepBack, SessionRefusal,
    };
    use alloc::boxed::Box;

    impl SignQuery for Signs<'_> {
        fn contains_kind(&self, kind: KernelEventKind) -> bool {
            self.log.contains_kind(kind)
        }
        fn remote_identity(&self, seq: u32) -> Option<RemoteLifecycleIdentity> {
            self.log.remote_identity(seq)
        }
    }
    impl ReusableStepBack<PORTS> for Back {
        type Next = ();
        fn preflight_next(&self, _: &(), _: &dyn ValueStorage) -> bool {
            true
        }
        fn begin_next(&mut self, _: ()) {
            panic!("faulted invocation cannot rearm")
        }
    }
    #[test]
    fn publication_fault_rejects_rearm_even_with_fresh_evidence() {
        let routed = Cell::new(0);
        let mut session = PreparedKernelSession::new(Box::new(fixture(&routed, 2, 4)))
            .unwrap_or_else(|_| panic!("fresh kernel"));
        assert_eq!(
            session.step(),
            Err(SchedulerError::Sign(SignError::SequenceOverflow))
        );
        session.cancel().unwrap();
        let next = fixture(&routed, 4, 4).signs;
        let refusal = session.begin_next([(); 4], next).err().unwrap();
        assert_eq!(refusal.reason, SessionRefusal::NotNormallyDrained);
        assert!(refusal.signs.is_empty());
        assert_eq!(session.kernel().values().used_items(), 0);
    }
}

#[test]
fn complete_publication_retains_exactly_one_reference_per_recipient() {
    let routed = Cell::new(0);
    let mut kernel = fixture(&routed, 4, 4);
    assert_eq!(
        kernel.step(),
        Ok(SchedulerStatus::Progress { node: NodeId(0) })
    );
    assert_eq!(routed.get(), 3);
    let published = kernel.queue_slots[0].unwrap();
    assert_eq!(kernel.queue_slots, [Some(published); 3]);
    assert_eq!(kernel.values().reference_count(published), Ok(3));
    assert_eq!(kernel.drivers[0].committed, 1);
    kernel.cancel().unwrap();
    assert_eq!(
        kernel.values().reference_count(published),
        Err(StorageError::StaleReference)
    );
    let retired = kernel.try_retire().unwrap_or_else(|_| panic!("cancelled"));
    assert!(!retired.commit_faulted);
}
