//! Post-retirement projection of measured command windows, the two endpoints
//! of each real transfer and original owner acknowledgement order.
use super::*;

pub(super) fn effects(run: &NumericValueRun, trace: &Trace) {
    let r = &run.report.retirement;
    let w = &r.workers[0];
    let part = &r.plan.as_ref().unwrap().fragments[0];
    let mut prior = None;
    let mut ack = w
        .local_signs
        .iter()
        .filter(|e| e.kind == Event::HostCallCompleted);
    for (ordinal, (sign, obs)) in run
        .sign_identities
        .iter()
        .zip(&run.observations)
        .enumerate()
    {
        let kind = match &obs.kind {
            ObservationKind::ValuePresented { label, .. } => {
                let (node, id, start, end) = trace.acks[ordinal].unwrap();
                let event = ack.next().unwrap();
                assert_eq!(w.original_nodes[usize::from(event.node.0)], node);
                assert_eq!(event.request, Some(id));
                let mut requests = trace
                    .taken
                    .iter()
                    .flatten()
                    .filter(|(n, i, _)| *n == node && *i == id);
                let taken = requests.next().unwrap().2;
                assert!(requests.next().is_none());
                assert!(
                    taken <= start
                        && start <= end
                        && prior.is_none_or(|(seq, t)| seq < event.sequence && t <= start)
                );
                prior = Some((event.sequence, end));
                let placement = obs.placement_id.as_ref().unwrap();
                assert!(part.execution_regions[0]
                    .admitted_placements
                    .contains(placement));
                println!("effect ordinal={ordinal} label={label} lane=0 placement={} node={} request={} kernel_ack={} taken_ns={taken} ack_start_ns={start} ack_end_ns={end} pending_ns={}",placement.as_str(),node.0,id.0,event.sequence,start-taken);
                "Face"
            }
            ObservationKind::ValueAccepted { .. } => "Result",
            ObservationKind::PlanTerminal { .. } => "Terminal",
            _ => panic!("foreign observation"),
        };
        println!(
            "sign ordinal={ordinal} sequence={} kind={kind} id={}",
            sign.sequence,
            sign.sign_id.as_str()
        );
    }
    assert!(ack.next().is_none());
}

pub(super) fn evidence(
    run: &NumericValueRun,
    traces: &[Trace],
    table: &PreparedExecutionRegions<'_>,
) {
    let r = &run.report.retirement;
    let part = table.fragment();
    for (i, obs) in run.observations[..2].iter().enumerate() {
        let (node, _, _, _) = traces[0].acks[i].unwrap();
        assert_eq!(
            table.lowered().identity.placement_for_node(node),
            obs.placement_id.as_ref()
        );
    }
    let begin = traces.iter().map(|t| t.first).min().unwrap();
    let end = traces.iter().map(|t| t.last).max().unwrap();
    let window = end - begin;
    let mut tids = std::collections::BTreeSet::new();
    let config = RegionServiceConfig::new(traces.len().try_into().unwrap());
    let first = &part.execution_regions[0];
    for binding in [
        &first.lane_resource,
        &first.scheduling.worker_storage().unwrap().binding,
    ] {
        let pool = |o: &&ResourceObservation| {
            o.pool_id == binding.pool_id && o.class_id == binding.class_id
        };
        let before = r.admission_observations.iter().find(pool).unwrap();
        let held = run.report.held.iter().find(pool).unwrap();
        for obs in [before, held] {
            assert_eq!(obs.host_id, part.host_id);
            assert_eq!(obs.boot_id, part.boot_id);
            assert_eq!(obs.offer_generation, part.offer_generation);
        }
        let units = binding.units * u32::from(config.lanes);
        assert_ne!(before.sign_id, held.sign_id);
        assert_eq!(
            before.unreserved_units.checked_sub(held.unreserved_units),
            Some(units)
        );
        println!(
            "reserved pool={} units={units} prior={} held={} before_sign={} held_sign={}",
            binding.pool_id.as_str(),
            before.unreserved_units,
            held.unreserved_units,
            before.sign_id.as_str(),
            held.sign_id.as_str()
        );
    }
    for (w, t) in r.workers.iter().zip(traces) {
        let region = &part.execution_regions[w.lane];
        let storage = region.scheduling.worker_storage().unwrap();
        let m = w.memory.unwrap();
        assert!(t.tid > 0 && tids.insert(t.tid));
        assert!(t.commands > 0 && t.first < t.last && t.busy <= t.last - t.first);
        assert_eq!(region.execution_profile_id, config.execution_profile_id());
        assert_eq!(region.lane_resource, first.lane_resource);
        assert_eq!(storage, first.scheduling.worker_storage().unwrap());
        assert_eq!(m.stack_reservation_bytes, storage.stack_bytes as usize);
        assert_eq!(m.scratch_bytes, storage.scratch_bytes as usize);
        assert!(m.total_admitted_bytes <= storage.binding.units as usize);
        println!("occupancy lane={} region={} profile={} tid={} commands={} first_ns={} last_ns={} window_ns={window} busy_ns={} thread_ns={} busy_permille={} budget={} managed={} kernel={} identity={} stack={} scratch={} mailbox={} local_signs={} remote_signs={}",w.lane,region.region_id.as_str(),region.execution_profile_id.as_str(),t.tid,t.commands,t.first,t.last,t.busy,t.thread_cpu,u128::from(t.busy)*1000/u128::from(window),storage.binding.units,m.total_admitted_bytes,m.kernel_backing_bytes,m.identity_backing_bytes,m.stack_reservation_bytes,m.scratch_bytes,config.transfer_bytes,w.local_signs.len(),w.remote_signs.len());
        for id in &region.admitted_placements {
            let p = part
                .placements
                .iter()
                .find(|p| &p.placement_id == id)
                .unwrap();
            let node = table.lowered().identity.node_for_placement(id).unwrap();
            let mut done = w.local_signs.iter().filter(|s| {
                s.kind == Event::BackCompleted && w.original_nodes[usize::from(s.node.0)] == node
            });
            let seq = done.next().unwrap().sequence;
            assert!(done.next().is_none());
            println!(
                "commit lane={} local_seq={seq} node={} placement={} kind={} back={}",
                w.lane,
                node.0,
                id.as_str(),
                p.kind_id.as_str(),
                p.implementation_id.as_str()
            );
        }
    }
    // A missing edge must not count as a cheaper layout. The exact
    // balanced cuts differ between dedicated and shared receivers.
    let (width, crossings) = match traces.len() {
        1 => (8, 0),
        2 => (4, 2),
        3 => (3, 2),
        4 => (2, 4),
        _ => unreachable!(),
    };
    assert_eq!(
        part.execution_regions
            .iter()
            .map(|r| r.admitted_placements.len())
            .max(),
        Some(width)
    );
    assert_eq!(table.transfers().len(), crossings);
    let mut bytes = 0;
    for cut in table.transfers() {
        let i = usize::from(cut.cord().0);
        let src = cut.source_region();
        let dst = cut.sink_region();
        let c = cut.connection();
        assert!(src > dst);
        let (seq, len, offer) = traces[src].cuts[i].offer.unwrap();
        let (accepted, admit) = traces[dst].cuts[i].admitted.unwrap();
        let (acked, delivered) = traces[src].cuts[i].delivered.unwrap();
        assert_eq!((seq, accepted, acked), (0, 0, 0));
        assert!(offer <= admit && admit <= delivered);
        assert_eq!(c.item_capacity, 1);
        assert!(
            len > 0 && len <= c.byte_capacity as usize && len <= config.transfer_bytes as usize
        );
        bytes += len;
        println!("transfer cord={i} connection={} type={} source={src} sink={dst} item={seq} bytes={len} capacity={} offer_ns={offer} admit_ns={admit} delivered_ns={delivered} wait_for_ack_ns={}",c.connection_id.as_str(),c.value_kind.as_str(),c.byte_capacity,delivered-admit);
    }
    let cuts = traces.iter().flat_map(|t| &t.cuts);
    for count in [
        cuts.clone().filter(|c| c.offer.is_some()).count(),
        cuts.clone().filter(|c| c.admitted.is_some()).count(),
        cuts.filter(|c| c.delivered.is_some()).count(),
    ] {
        assert_eq!(count, table.transfers().len());
    }
    println!(
        "movement lanes={} items={} bytes={bytes} pressured={} rounds={}",
        traces.len(),
        table.transfers().len(),
        run.report.pressured_transfers,
        run.report.rounds
    );
    for (id, bins) in &run.results {
        println!(
            "binary32 placement={} components={:?}",
            id.as_str(),
            bins.map(f32::to_bits)
        );
    }
}
