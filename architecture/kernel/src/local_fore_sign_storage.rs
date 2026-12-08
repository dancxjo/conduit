//! Storage proof only. The eventual caller must establish the settled
//! watermark from the admitted kernel, before asking to retire history.
use super::*;

pub(crate) fn retire_ingress(
    log: &mut HostedSignLog,
    endpoint: RemoteEndpointId,
    cord: CordId,
    settled_before: u64,
) -> Result<u16, SignError> {
    retire_lifecycle(
        log,
        endpoint,
        cord,
        RemoteCordDirection::Ingress,
        settled_before,
    )
}

pub(crate) fn retire_egress(
    log: &mut HostedSignLog,
    endpoint: RemoteEndpointId,
    cord: CordId,
    settled_before: u64,
) -> Result<u16, SignError> {
    retire_lifecycle(
        log,
        endpoint,
        cord,
        RemoteCordDirection::Egress,
        settled_before,
    )
}

fn retire_lifecycle(
    log: &mut HostedSignLog,
    endpoint: RemoteEndpointId,
    cord: CordId,
    direction: RemoteCordDirection,
    settled_before: u64,
) -> Result<u16, SignError> {
    let eligible_lifecycle = |event: KernelEvent, identity: RemoteLifecycleIdentity| {
        identity.direction == direction
            && identity.endpoint == endpoint
            && identity.cord == cord
            && identity.sequence < settled_before
            && matches!(
                (direction, event.kind),
                (
                    RemoteCordDirection::Ingress,
                    KernelEventKind::RemoteInputAdmitted
                ) | (
                    RemoteCordDirection::Egress,
                    KernelEventKind::RemoteValueOffered
                        | KernelEventKind::RemoteValueAccepted
                        | KernelEventKind::RemoteValueDelivered
                )
            )
    };
    let mut gap = log.retention_gap;
    let mut remote_cursor = 0;
    let mut count = 0;
    let mut eligible = |event: KernelEvent| -> bool {
        let Some(entry) = log.remote_entries.get(remote_cursor).copied().flatten() else {
            return false;
        };
        if entry.event_sequence != event.sequence {
            return false;
        }
        remote_cursor += 1;
        eligible_lifecycle(event, entry.identity)
    };
    for event in log.events() {
        if eligible(event) {
            sign_retention::extend_sign_gap(&mut gap, event.sequence)?;
            count += 1;
        }
    }
    if count == 0 {
        return Ok(0);
    }

    let mut next_event = 0;
    let mut next_remote = 0;
    let mut read_remote = 0;
    for read_event in 0..usize::from(log.len) {
        let entry = log.entries[read_event].expect("retained event slot");
        let event = KernelEvent::from(entry);
        let remote = log
            .remote_entries
            .get(read_remote)
            .copied()
            .flatten()
            .filter(|remote| remote.event_sequence == event.sequence);
        let retired = remote.is_some_and(|remote| eligible_lifecycle(event, remote.identity));
        if let Some(remote) = remote {
            read_remote += 1;
            if !retired {
                log.remote_entries[next_remote] = Some(remote);
                next_remote += 1;
            }
        }
        if !retired {
            log.entries[next_event] = Some(entry);
            next_event += 1;
        }
    }
    log.entries[next_event..usize::from(log.len)].fill(None);
    log.remote_entries[next_remote..usize::from(log.remote_len)].fill(None);
    log.len -= count;
    log.retained_items -= count;
    log.remote_len -= count;
    log.used_bytes -= u32::from(count) * size_of::<KernelEvent>() as u32;
    log.remote_used_bytes -= remote_sign_storage_bytes(count).expect("retained charge already fit");
    log.retention_gap = gap;
    Ok(count)
}

#[cfg(test)]
#[test]
fn settled_ingress_reuses_storage_and_preserves_pending_and_terminal_evidence() {
    let mut log = HostedSignLog::new_with_remote_storage(
        4,
        4 * size_of::<KernelEvent>() as u32,
        4,
        remote_sign_storage_bytes(4).unwrap(),
    )
    .unwrap();
    let endpoint = RemoteEndpointId(1);
    let cord = CordId(1);
    let identity = RemoteLifecycleIdentity {
        endpoint,
        cord,
        direction: RemoteCordDirection::Ingress,
        sequence: 0,
    };
    let foreign = log
        .record_remote(
            NodeId(0),
            PortId(0),
            KernelEventKind::RemoteInputAdmitted,
            RemoteLifecycleIdentity {
                cord: CordId(2),
                ..identity
            },
        )
        .unwrap();
    let terminal = log
        .record_remote(
            NodeId(0),
            PortId(0),
            KernelEventKind::RemoteInputClosed,
            identity,
        )
        .unwrap();
    let capacity = log.allocation_capacity();
    for sequence in 0..100 {
        let pending = log
            .record_remote(
                NodeId(0),
                PortId(0),
                KernelEventKind::RemoteInputAdmitted,
                RemoteLifecycleIdentity {
                    sequence,
                    ..identity
                },
            )
            .unwrap();
        assert_eq!(
            retire_ingress(&mut log, endpoint, cord, sequence).unwrap(),
            0
        );
        assert!(log.remote_identity(pending.sequence).is_some());
        assert_eq!(
            retire_ingress(&mut log, endpoint, cord, sequence + 1).unwrap(),
            1
        );
        assert!(log.remote_identity(pending.sequence).is_none());
        assert!(log.remote_identity(foreign.sequence).is_some());
        assert!(log.remote_identity(terminal.sequence).is_some());
    }
    assert_eq!(
        log.retention_gap(),
        Some(SignRetentionGap {
            first_sequence: 2,
            last_sequence: 101,
            entries: 100
        })
    );
    assert_eq!(log.allocation_capacity(), capacity);
}

#[cfg(test)]
#[test]
fn settled_local_egress_preserves_latest_pending_foreign_and_terminal_signs() {
    let mut log = HostedSignLog::new_with_remote_storage(
        12,
        12 * size_of::<KernelEvent>() as u32,
        12,
        remote_sign_storage_bytes(12).unwrap(),
    )
    .unwrap();
    let identity = RemoteLifecycleIdentity {
        endpoint: RemoteEndpointId(1),
        cord: CordId(1),
        direction: RemoteCordDirection::Egress,
        sequence: 0,
    };
    let mut record = |kind, identity| {
        log.record_remote(NodeId(0), PortId(0), kind, identity)
            .unwrap()
    };
    for kind in [
        KernelEventKind::RemoteValueOffered,
        KernelEventKind::RemoteValueAccepted,
        KernelEventKind::RemoteValueDelivered,
    ] {
        record(kind, identity);
    }
    let latest = record(
        KernelEventKind::RemoteValueDelivered,
        RemoteLifecycleIdentity {
            sequence: 1,
            ..identity
        },
    );
    let pending = record(
        KernelEventKind::RemoteValueOffered,
        RemoteLifecycleIdentity {
            sequence: 2,
            ..identity
        },
    );
    let foreign = record(
        KernelEventKind::RemoteValueDelivered,
        RemoteLifecycleIdentity {
            cord: CordId(2),
            ..identity
        },
    );
    let terminal = record(KernelEventKind::RemoteOutputClosed, identity);
    let capacity = log.allocation_capacity();
    assert_eq!(
        retire_egress(&mut log, identity.endpoint, identity.cord, 1).unwrap(),
        3
    );
    assert_eq!(log.retention_gap().unwrap().entries, 3);
    for event in [latest, pending, foreign, terminal] {
        assert!(log.remote_identity(event.sequence).is_some());
    }
    assert_eq!(log.allocation_capacity(), capacity);
}
