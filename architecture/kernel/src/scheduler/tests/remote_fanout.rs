use super::*;
use crate::SignError;
const TARGETS: [(RemoteEndpointId, CordId); 2] = [
    (RemoteEndpointId(0), CordId(0)),
    (RemoteEndpointId(1), CordId(1)),
];
type FanoutScheduler =
    FixedScheduler<Driver, FixedValueStore<2, 4>, FixedSignLog<16>, 2, 2, PORTS, 2, 2, 1>;
fn scheduler(remote_items: u16) -> FanoutScheduler {
    scheduler_with_policy(remote_items, AssignedPressurePolicy::default())
}
fn scheduler_with_policy(remote_items: u16, policy: AssignedPressurePolicy) -> FanoutScheduler {
    scheduler_with_bound(remote_items, policy, 4)
}
fn scheduler_with_bound(
    remote_items: u16,
    policy: AssignedPressurePolicy,
    bound: u32,
) -> FanoutScheduler {
    let signs = FixedSignLog::<16>::new_with_remote_storage(
        (16 * core::mem::size_of::<crate::KernelEvent>()) as u32,
        remote_items,
        crate::remote_sign_storage_bytes(remote_items).unwrap(),
    )
    .unwrap();
    scheduler_with_signs(policy, bound, signs)
}

fn scheduler_with_signs<E: SignSink>(
    policy: AssignedPressurePolicy,
    bound: u32,
    signs: E,
) -> FixedScheduler<Driver, FixedValueStore<2, 4>, E, 2, 2, PORTS, 2, 2, 1> {
    let endpoints = [RemoteEndpointId(0), RemoteEndpointId(1)];
    let mut routes = FixedRoutes::<2, 1>::new(PORTS as u16);
    routes.seal().unwrap();
    let capacity = |slot_start| CordCapacity {
        slot_start,
        item_capacity: 1,
        byte_capacity: 4,
        pressure_policy: policy,
    };
    FixedScheduler::<_, _, _, 2, 2, PORTS, 2, 2, 1>::new(
        [node([Some(CordId(0)), None]), node([Some(CordId(1)), None])],
        [
            CordSpec::remote_ingress(CordId(0), endpoints[0], (NodeId(0), PortId(0)), capacity(0)),
            CordSpec::remote_ingress(CordId(1), endpoints[1], (NodeId(1), PortId(0)), capacity(1))
                .with_maximum_value_bytes(bound),
        ],
        routes,
        [
            Driver::Sink {
                seen: [None; 4],
                len: 0,
                stall: false,
            },
            Driver::BlockedSink { cancelled: false },
        ],
        FixedValueStore::<2, 4>::new(8).unwrap(),
        signs,
    )
    .unwrap()
}
#[test]
fn pressured_remote_ingress_branch_refuses_atomic_payload_fanout_without_partial_delivery() {
    let targets = TARGETS;
    let mut scheduler = scheduler(16);

    assert_eq!(
        scheduler.admit_remote_input_fanout(&targets, 0, b"seed"),
        Ok(RemoteIngressOutcome::Accepted { sequence: 0 })
    );
    assert_eq!(
        scheduler.step(),
        Ok(SchedulerStatus::Progress { node: NodeId(0) })
    );
    assert_eq!(scheduler.cord_usage(CordId(0)).unwrap(), (0, 0));
    assert_eq!(scheduler.cord_usage(CordId(1)).unwrap(), (1, 4));

    assert_eq!(
        scheduler.admit_remote_input_fanout(&targets, 1, b"next"),
        Ok(RemoteIngressOutcome::Full { sequence: 1 })
    );
    assert_eq!(scheduler.cord_usage(CordId(0)).unwrap(), (0, 0));
    assert_eq!(scheduler.cord_usage(CordId(1)).unwrap(), (1, 4));
    assert_eq!(scheduler.values().used_items(), 1);
}

#[test]
fn invalid_or_pressured_closure_leaves_every_ingress_branch_open() {
    let mut invalid = scheduler(16);
    assert_eq!(
        invalid.close_remote_input_fanout(&[TARGETS[0], (RemoteEndpointId(99), CordId(1)),]),
        Err(SchedulerError::InvalidRemoteCordAccess)
    );
    assert!(!invalid.cords[0].producer_closed);
    assert!(!invalid.cords[1].producer_closed);
    let mut pressured = scheduler(1);
    assert_eq!(
        pressured.close_remote_input_fanout(&TARGETS),
        Err(SchedulerError::Sign(SignError::RemoteItemCapacityExceeded))
    );
    assert!(!pressured.cords[0].producer_closed);
    assert!(!pressured.cords[1].producer_closed);
    invalid.close_remote_input_fanout(&TARGETS).unwrap();
    assert!(invalid.cords[0].producer_closed && invalid.cords[1].producer_closed);
    let signs = invalid.signs().events().count();
    invalid.close_remote_input_fanout(&TARGETS).unwrap();
    assert_eq!(invalid.signs().events().count(), signs);
}
#[test]
fn abnormal_closure_preserves_one_exact_terminal_on_every_branch() {
    let mut scheduler = scheduler(16);
    let terminal = CanonicalValue::new(b"lost").unwrap();
    scheduler
        .close_remote_input_fanout_abnormal(&TARGETS, terminal)
        .unwrap();
    assert_eq!(scheduler.cords[0].abnormal_terminal, Some(terminal));
    assert_eq!(scheduler.cords[1].abnormal_terminal, Some(terminal));
    assert_eq!(
        scheduler.close_remote_input_fanout(&TARGETS),
        Err(SchedulerError::RemoteDeliveryRejected)
    );
}

#[test]
fn exhausted_sign_sequence_refuses_fanout_before_payload_or_closure_mutation() {
    for close in [false, true] {
        let mut scheduler = scheduler(16);
        scheduler.signs.next_sequence = u32::MAX - 1;
        let before = scheduler.signs.entries;
        let result = if close {
            scheduler.close_remote_input_fanout(&TARGETS)
        } else {
            scheduler
                .admit_remote_input_fanout(&TARGETS, 0, b"seed")
                .map(|_| ())
        };
        assert_eq!(
            result,
            Err(SchedulerError::Sign(SignError::SequenceOverflow))
        );
        assert_eq!(scheduler.signs.entries, before);
        assert_eq!(scheduler.signs.next_sequence, u32::MAX - 1);
        assert_eq!(scheduler.signs.remote_len, 0);
        assert_eq!(scheduler.values().used_items(), 0);
        for (_, cord) in TARGETS {
            assert_eq!(scheduler.cord_usage(cord).unwrap(), (0, 0));
            let state = &scheduler.cords[usize::from(cord.0)];
            assert_eq!(state.next_remote_sequence, 0);
            assert!(!state.producer_closed);
        }
    }
}

#[test]
fn empty_remote_payload_obeys_item_pressure_without_allocating_or_partial_fanout() {
    for fanout in [false, true] {
        let mut scheduler = scheduler(16);
        scheduler
            .admit_remote_input_fanout(&TARGETS, 0, b"seed")
            .unwrap();
        scheduler.step().unwrap();
        let signs = scheduler.signs.entries;
        let values = scheduler
            .values
            .slots
            .map(|slot| (slot.generation, slot.references, slot.len, slot.bytes));
        let outcome = if fanout {
            scheduler.admit_remote_input_fanout(&TARGETS, 1, b"")
        } else {
            scheduler.admit_remote_input(TARGETS[1].0, TARGETS[1].1, 1, b"")
        };
        assert_eq!(outcome, Ok(RemoteIngressOutcome::Full { sequence: 1 }));
        assert_eq!(scheduler.signs.entries, signs);
        assert_eq!(
            scheduler.values.slots.map(|slot| (
                slot.generation,
                slot.references,
                slot.len,
                slot.bytes
            )),
            values
        );
        assert_eq!(scheduler.cord_usage(CordId(0)).unwrap(), (0, 0));
        assert_eq!(scheduler.cord_usage(CordId(1)).unwrap(), (1, 4));
        assert_eq!(scheduler.cords[0].next_remote_sequence, 1);
        assert_eq!(scheduler.cords[1].next_remote_sequence, 1);
    }
}

#[test]
fn empty_remote_payload_is_admitted_with_item_room_and_pressured_when_slots_fill() {
    let mut scheduler = scheduler(16);
    assert_eq!(
        scheduler.admit_remote_input_fanout(&TARGETS, 0, b""),
        Ok(RemoteIngressOutcome::Accepted { sequence: 0 })
    );
    for (_, cord) in TARGETS {
        assert_eq!(scheduler.cord_usage(cord).unwrap(), (1, 0));
    }
    assert_eq!(scheduler.values().used_items(), 1);
    assert_eq!(scheduler.values().used_bytes(), 0);
    assert_eq!(
        scheduler.admit_remote_input_fanout(&TARGETS, 1, b""),
        Ok(RemoteIngressOutcome::Full { sequence: 1 })
    );
}

#[test]
fn empty_remote_fanout_preserves_admitted_coalescing_policy() {
    let mut scheduler = scheduler_with_policy(16, AssignedPressurePolicy::CoalesceLatest);
    scheduler
        .admit_remote_input_fanout(&TARGETS, 0, b"seed")
        .unwrap();
    assert_eq!(
        scheduler.admit_remote_input_fanout(&TARGETS, 1, b""),
        Ok(RemoteIngressOutcome::Accepted { sequence: 1 })
    );
    for (_, cord) in TARGETS {
        assert_eq!(scheduler.cord_usage(cord).unwrap(), (1, 0));
    }
    assert_eq!(scheduler.values().used_items(), 1);
    assert_eq!(scheduler.values().used_bytes(), 0);
}

#[test]
fn remote_fanout_coalescing_reports_only_committed_replacements() {
    use crate::debug_observation::{
        DebugEventKind, DebugExecutionIdentity, DebugNodeBinding, DebugObservationBuffer,
        DebugObservationRecord, DebugSubject, ObservedSignSink,
    };
    let execution = DebugExecutionIdentity {
        body: [3; 32],
        plan: [4; 32],
        play: [5; 32],
    };
    let inner = FixedSignLog::<16>::new_with_remote_storage(
        (16 * core::mem::size_of::<crate::KernelEvent>()) as u32,
        16,
        crate::remote_sign_storage_bytes(16).unwrap(),
    )
    .unwrap();
    let mut signs = ObservedSignSink::detached(
        inner,
        execution,
        [DebugNodeBinding { host: 0, plot: 0 }; 2],
        [[None; PORTS]; 2],
    );
    signs
        .attach(
            DebugObservationBuffer::<8>::new(
                execution,
                8,
                8 * core::mem::size_of::<DebugObservationRecord>() as u32,
                8,
            )
            .unwrap(),
        )
        .unwrap();
    let mut scheduler = scheduler_with_signs(AssignedPressurePolicy::CoalesceLatest, 4, signs);
    assert_eq!(
        scheduler.admit_remote_input_fanout(&TARGETS, 0, b"seed"),
        Ok(RemoteIngressOutcome::Accepted { sequence: 0 }),
    );
    assert_eq!(scheduler.signs.observations().unwrap().len(), 0);
    assert_eq!(
        scheduler.admit_remote_input_fanout(
            &[TARGETS[0], (RemoteEndpointId(99), CordId(1))],
            1,
            b"bad"
        ),
        Err(SchedulerError::InvalidRemoteCordAccess),
    );
    assert_eq!(scheduler.signs.observations().unwrap().len(), 0);
    assert_eq!(
        scheduler.admit_remote_input_fanout(&TARGETS, 1, b""),
        Ok(RemoteIngressOutcome::Accepted { sequence: 1 }),
    );
    let history = scheduler.signs.observations().unwrap();
    assert_eq!(history.len(), 2);
    for (index, (_, cord)) in TARGETS.iter().enumerate() {
        let record = history.record(index).unwrap();
        assert_eq!(record.kind, DebugEventKind::ValueCoalesced);
        assert_eq!(record.subject, DebugSubject::Cord(*cord));
        assert_eq!(record.value_bytes, 0);
    }
    assert_eq!(scheduler.signs.inner().events().count(), 4);
}

#[test]
fn remote_fanout_pressure_cannot_hide_invalid_or_stale_sibling_targets() {
    for scenario in 0..3 {
        for reverse in [false, true] {
            let mut scheduler = scheduler(16);
            scheduler
                .admit_remote_input_fanout(&TARGETS, 0, b"seed")
                .unwrap();
            scheduler.step().unwrap();
            let other = match scenario {
                0 => TARGETS[1], // Duplicate of the pressured branch.
                1 => (RemoteEndpointId(99), CordId(0)),
                _ => {
                    scheduler.cords[0].next_remote_sequence = 0;
                    TARGETS[0]
                }
            };
            let targets = if reverse {
                [other, TARGETS[1]]
            } else {
                [TARGETS[1], other]
            };
            let signs = scheduler.signs.entries;
            let values = scheduler
                .values
                .slots
                .map(|slot| (slot.generation, slot.references, slot.len, slot.bytes));
            let expected = if scenario == 2 {
                SchedulerError::RemoteSequenceRejected
            } else {
                SchedulerError::InvalidRemoteCordAccess
            };
            assert_eq!(
                scheduler.admit_remote_input_fanout(&targets, 1, b"next"),
                Err(expected)
            );
            assert_eq!(scheduler.signs.entries, signs);
            assert_eq!(
                scheduler.values.slots.map(|slot| (
                    slot.generation,
                    slot.references,
                    slot.len,
                    slot.bytes
                )),
                values
            );
            assert_eq!(scheduler.cord_usage(CordId(0)).unwrap(), (0, 0));
            assert_eq!(scheduler.cord_usage(CordId(1)).unwrap(), (1, 4));
        }
    }
}

#[test]
fn remote_fanout_rejects_more_targets_than_admitted_cords_even_under_pressure() {
    let mut scheduler = scheduler(16);
    scheduler
        .admit_remote_input_fanout(&TARGETS, 0, b"seed")
        .unwrap();
    assert_eq!(
        scheduler.admit_remote_input_fanout(&[TARGETS[0], TARGETS[1], TARGETS[0]], 1, b"next"),
        Err(SchedulerError::InvalidRemoteCordAccess)
    );
}

#[test]
fn remote_payloads_obey_semantic_value_bounds_before_pressure_or_coalescing() {
    for policy in [
        AssignedPressurePolicy::default(),
        AssignedPressurePolicy::CoalesceLatest,
    ] {
        for fanout in [false, true] {
            for pressured in [false, true] {
                let mut scheduler = scheduler_with_bound(16, policy, 2);
                if pressured {
                    scheduler
                        .admit_remote_input_fanout(&TARGETS, 0, b"ok")
                        .unwrap();
                }
                let sequence = u64::from(pressured);
                let signs = scheduler.signs.entries;
                let items = scheduler.values.used_items();
                let bytes = scheduler.values.used_bytes();
                let queues = scheduler
                    .cords
                    .map(|c| (c.len, c.queued_bytes, c.next_remote_sequence));
                let heads = [scheduler.peek(0).unwrap(), scheduler.peek(1).unwrap()];
                let ready = [scheduler.ready.contains(0), scheduler.ready.contains(1)];
                let result = if fanout {
                    scheduler.admit_remote_input_fanout(&TARGETS, sequence, b"big")
                } else {
                    scheduler.admit_remote_input(RemoteEndpointId(1), CordId(1), sequence, b"big")
                };
                assert_eq!(result, Err(SchedulerError::SemanticValueBoundExceeded));
                assert_eq!(scheduler.signs.entries, signs);
                assert_eq!(scheduler.values.used_items(), items);
                assert_eq!(scheduler.values.used_bytes(), bytes);
                assert_eq!(
                    scheduler
                        .cords
                        .map(|c| (c.len, c.queued_bytes, c.next_remote_sequence)),
                    queues
                );
                assert_eq!(
                    [scheduler.peek(0).unwrap(), scheduler.peek(1).unwrap()],
                    heads
                );
                assert_eq!(
                    [scheduler.ready.contains(0), scheduler.ready.contains(1)],
                    ready
                );
                if !pressured {
                    assert_eq!(
                        scheduler.admit_remote_input_fanout(&TARGETS, sequence, b"ok"),
                        Ok(RemoteIngressOutcome::Accepted { sequence })
                    );
                }
                scheduler.cancel().unwrap();
                assert_eq!(scheduler.values.used_items(), 0);
            }
        }
    }
}

fn retire_value_slots(scheduler: &mut FanoutScheduler, slots: u16) -> ValueRef {
    let mut first = None;
    for slot in 0..slots {
        for generation in 1..=u16::MAX {
            let value = scheduler.store_host_value(b"x").unwrap();
            first.get_or_insert(value);
            assert_eq!((value.slot, value.generation), (slot, generation));
            scheduler.discard_host_value(value).unwrap();
        }
    }
    first.unwrap()
}
#[test]
fn exhausted_generations_refuse_remote_publication_without_state_changes() {
    for fanout in [false, true] {
        let mut scheduler = scheduler(16);
        scheduler.step().unwrap();
        scheduler.step().unwrap();
        assert_eq!(scheduler.step(), Ok(SchedulerStatus::Idle));
        let stale = retire_value_slots(&mut scheduler, 2);
        let signs = scheduler.signs.entries;
        assert!(!scheduler.has_ready_work());
        for _ in 0..2 {
            let result = if fanout {
                scheduler.admit_remote_input_fanout(&TARGETS, 0, b"n")
            } else {
                scheduler.admit_remote_input(TARGETS[0].0, TARGETS[0].1, 0, b"n")
            };
            assert_eq!(
                result,
                Err(SchedulerError::Storage(
                    crate::StorageError::GenerationExhausted
                ))
            );
            assert_eq!(scheduler.signs.entries, signs);
            assert_eq!(scheduler.signs.remote_len(), 0);
            assert_eq!(scheduler.values.used_items(), 0);
            assert_eq!(scheduler.values.used_bytes(), 0);
            assert!(!scheduler.has_ready_work());
            assert_eq!(
                scheduler.host_value(stale),
                Err(SchedulerError::Storage(crate::StorageError::StaleReference))
            );
            for state in &scheduler.cords {
                assert_eq!(state.len, 0);
                assert_eq!(state.next_remote_sequence, 0);
                assert!(!state.producer_closed);
            }
        }
        // Remote closure is metadata-only and still fits its admitted Sign storage.
        scheduler.close_remote_input_fanout(&TARGETS).unwrap();
        assert_eq!(scheduler.signs.remote_len(), 2);
        assert!(scheduler.cords.iter().all(|cord| cord.producer_closed));
        assert_eq!(
            scheduler.admit_remote_input_fanout(&TARGETS, 0, b"n"),
            Err(SchedulerError::RemoteSequenceRejected)
        );
        scheduler.cancel().unwrap();
    }
}
#[test]
fn shared_remote_publication_uses_remaining_fresh_generation_slot() {
    let mut scheduler = scheduler(16);
    let stale = retire_value_slots(&mut scheduler, 1);
    assert_eq!(
        scheduler.admit_remote_input_fanout(&TARGETS, 0, b"n"),
        Ok(RemoteIngressOutcome::Accepted { sequence: 0 })
    );
    let value = scheduler.peek(0).unwrap().unwrap();
    assert_eq!((value.slot, value.generation), (1, 1));
    assert_eq!(scheduler.peek(1).unwrap(), Some(value));
    assert_eq!(scheduler.values.reference_count(value), Ok(2));
    assert_eq!(scheduler.values.used_items(), 1);
    assert_eq!(
        scheduler.host_value(stale),
        Err(SchedulerError::Storage(crate::StorageError::StaleReference))
    );
    scheduler.cancel().unwrap();
    assert_eq!(scheduler.values.used_items(), 0);
}
