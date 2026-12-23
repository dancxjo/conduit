//! Linux diagnostic for the public region service. A successful transfer alone
//! says nothing about simultaneous progress. Timing is reported separately.
use super::*;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy)]
struct Interval {
    tid: libc::pid_t,
    start_ns: u64,
    end_ns: u64,
    cpu_ns: u64,
}

fn now(clock: libc::clockid_t) -> u64 {
    let mut value = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime writes one valid timespec to this local pointer.
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut value) }, 0);
    u64::try_from(value.tv_sec).unwrap() * 1_000_000_000 + u64::try_from(value.tv_nsec).unwrap()
}

#[derive(Default)]
pub(super) struct Timing([OnceLock<Interval>; 2]);
impl Timing {
    pub(super) fn compute(&self, seed: u8) -> u8 {
        let slot = &self.0[usize::from(seed - 42)];
        // SAFETY: gettid takes no arguments and reads the calling thread ID.
        let tid = unsafe { libc::gettid() };
        let start_ns = now(libc::CLOCK_MONOTONIC);
        let before = now(libc::CLOCK_THREAD_CPUTIME_ID);
        // Each group of 512 consecutive bytes sums to zero modulo 256.
        // The fixed reduction therefore implements the original byte exactly.
        let mut value = seed;
        for i in 0..4_194_304u32 {
            value = value.wrapping_add(std::hint::black_box(i as u8));
        }
        let cpu_ns = now(libc::CLOCK_THREAD_CPUTIME_ID) - before;
        let end_ns = now(libc::CLOCK_MONOTONIC);
        slot.set(Interval {
            tid,
            start_ns,
            end_ns,
            cpu_ns,
        })
        .expect("duplicate source step");
        value
    }
}

// A wall intersection can include a descheduled worker. CPU time in excess
// of the enclosing wall interval requires simultaneous execution. Keep a
// millisecond of measurement margin and cap credit at the wall intersection.
fn overlap_ns(a: Interval, b: Interval) -> u64 {
    if a.tid == b.tid {
        return 0;
    }
    let intersection = a
        .end_ns
        .min(b.end_ns)
        .saturating_sub(a.start_ns.max(b.start_ns));
    let enclosing = a.end_ns.max(b.end_ns) - a.start_ns.min(b.start_ns);
    (a.cpu_ns + b.cpu_ns)
        .saturating_sub(enclosing)
        .saturating_sub(1_000_000)
        .min(intersection)
}

#[test]
fn wall_overlap_without_concurrent_cpu_is_inconclusive() {
    let a = Interval {
        tid: 1,
        start_ns: 0,
        end_ns: 20_000_000,
        cpu_ns: 10_000_000,
    };
    let b = Interval { tid: 2, ..a };
    assert_eq!(overlap_ns(a, b), 0);
    assert_eq!(
        overlap_ns(
            a,
            Interval {
                cpu_ns: 20_000_000,
                ..b
            }
        ),
        9_000_000
    );
    assert_eq!(
        overlap_ns(
            a,
            Interval {
                cpu_ns: 20_000_000,
                ..a
            }
        ),
        0
    );
}

#[test]
fn report_worker_cpu_and_monotonic_intervals_against_serial_reference() {
    for aligned in [false, true] {
        measure(aligned);
    }
}

fn measure(aligned: bool) {
    let plot = checked::for_timing(aligned);
    for lanes in [1u8, 2, 4] {
        let counts = Arc::new(fixture::Counts {
            timing: Some(Timing::default()),
            ..Default::default()
        });
        let (mut host, registry) = checked::initialized(&plot, &counts);
        let mut service =
            InitializedRegionService::initialize(&mut host, RegionServiceConfig::new(lanes))
                .unwrap();
        let draft = checked::draft(&plot, &service);
        let mut groups: Vec<_> = draft.fragments[0]
            .connections
            .iter()
            .map(|c| vec![c.sink_placement_id.clone(), c.source_placement_id.clone()])
            .collect();
        if lanes == 1 {
            let second = groups.pop().unwrap();
            groups[0].extend(second);
        }
        if lanes == 4 {
            groups = draft.fragments[0]
                .startup_order
                .iter()
                .map(|id| vec![id.clone()])
                .collect();
        }
        let plan = service.select_plan_regions(draft, groups, 4096).unwrap();
        assert_eq!(plan.source_document_id, plot.source_document_id);
        service.prepare(plan.clone(), &registry).unwrap();
        let mut execution = service.into_execution().unwrap();
        let play = execution.active_play().clone();
        for _ in 0..3 {
            advance(&mut execution);
            if counts.consumed.load(Ordering::SeqCst) == 2 {
                break;
            }
        }
        let receipt = execution.shutdown();
        retired(&receipt, &plan, &play);
        assert_eq!(counts.consumed.load(Ordering::SeqCst), 2);
        // A source also commits its terminal Step. Count the actual payload
        // publications in kernel Signs instead of counting Step callbacks.
        for kind in [
            conduit_kernel::KernelEventKind::ValueRouted,
            conduit_kernel::KernelEventKind::ValueConsumed,
        ] {
            assert_eq!(
                receipt
                    .workers
                    .iter()
                    .flat_map(|worker| &worker.local_signs)
                    .filter(|event| event.kind == kind)
                    .count(),
                2
            );
        }
        assert_eq!(counts.dropped.load(Ordering::SeqCst), 4);
        let [a, b] = counts
            .timing
            .as_ref()
            .unwrap()
            .0
            .each_ref()
            .map(|slot| *slot.get().unwrap());
        assert_eq!(a.tid == b.tid, lanes == 1);
        let overlap = overlap_ns(a, b);
        if lanes == 1 {
            assert_eq!(overlap, 0);
        }
        let status = if lanes == 1 {
            "serial"
        } else if overlap > 0 {
            "observed"
        } else {
            "inconclusive"
        };
        println!("region_cpu aligned={aligned} status={status} lanes={lanes} host={} boot={} source={} plan={} play={} a={a:?} b={b:?} overlap_ns={overlap}",play.host_id.as_str(),play.boot_id.as_str(),plan.source_document_id.as_str(),plan.plan_id.as_str(),play.active_play_id.as_str());
        for worker in &receipt.workers {
            println!(
                "lane={} nodes={:?} region={}",
                worker.lane,
                worker.original_nodes,
                worker.region_id.as_ref().unwrap().as_str()
            );
        }
        for observation in receipt.admission_observations {
            println!(
                "pool={} available={} generation={}",
                observation.pool_id.as_str(),
                observation.unreserved_units,
                observation.offer_generation.0
            );
        }
    }
}
