//! Synchronous worker Steps only. Storage belongs to the initialized mailbox.
//! A missing clock, unmatched completion or full capture loses evidence only.
use super::*;
use conduit_kernel::{KernelEventKind as Event, NodeId};
use conduit_observatory::lane_evidence::WorkerInterval;

#[derive(Clone, Copy)]
pub(crate) struct Consumption {
    pub(crate) node: NodeId,
    pub(crate) sequence: u32,
    pub(crate) queued_ns: u64,
    pub(crate) time: WorkerInterval,
    pub(crate) completed: Option<u32>,
}

#[derive(Default)]
pub(crate) struct Timing {
    queued: Option<u64>,
    // The installed closed profile admits at most twelve nodes, each
    // consuming at most once. Never overwrite samples in longer runs.
    pub(crate) samples: [Option<Consumption>; 12],
}

fn clock(id: libc::clockid_t) -> Option<u64> {
    let mut t = std::mem::MaybeUninit::uninit();
    // SAFETY: clock_gettime initializes one writable timespec on success.
    let t = unsafe {
        if libc::clock_gettime(id, t.as_mut_ptr()) != 0 {
            return None;
        }
        t.assume_init()
    };
    u64::try_from(t.tv_sec)
        .ok()?
        .checked_mul(1_000_000_000)?
        .checked_add(u64::try_from(t.tv_nsec).ok()?)
}

pub(super) struct Start {
    queued_ns: u64,
    start_ns: u64,
    cpu: u64,
    prior: Option<u32>,
}

impl Timing {
    pub(super) fn enqueue(&mut self) {
        self.queued = clock(libc::CLOCK_MONOTONIC);
    }

    pub(super) fn start(&mut self, kernel: Option<&PreparedRegionKernel>) -> Option<Start> {
        let queued_ns = self.queued.take()?;
        let prior = kernel?.retained_signs().next_back().map(|s| s.sequence);
        Some(Start {
            queued_ns,
            prior,
            start_ns: clock(libc::CLOCK_MONOTONIC)?,
            cpu: clock(libc::CLOCK_THREAD_CPUTIME_ID)?,
        })
    }

    pub(super) fn finish(&mut self, start: Start, kernel: &PreparedRegionKernel) -> Option<()> {
        let cpu_ns = clock(libc::CLOCK_THREAD_CPUTIME_ID)?.checked_sub(start.cpu)?;
        let end_ns = clock(libc::CLOCK_MONOTONIC)?;
        // SAFETY: Linux gettid takes no arguments.
        let tid = unsafe { libc::gettid() };
        // Inspect only the suffix published by this Step. Process consumption
        // first in case completion was published in the same Step.
        let fresh = || {
            kernel
                .retained_signs()
                .rev()
                .take_while(|s| start.prior.is_none_or(|p| s.sequence > p))
        };
        for event in fresh().filter(|e| e.kind == Event::ValueConsumed) {
            let slot = self.samples.iter_mut().find(|s| s.is_none())?;
            *slot = Some(Consumption {
                node: event.node,
                sequence: event.sequence,
                queued_ns: start.queued_ns,
                completed: None,
                time: WorkerInterval {
                    tid,
                    start_ns: start.start_ns,
                    end_ns,
                    cpu_ns,
                    committed_ns: None,
                },
            });
        }
        for event in fresh().filter(|e| e.kind == Event::BackCompleted) {
            for sample in self
                .samples
                .iter_mut()
                .flatten()
                .filter(|s| s.node == event.node && s.completed.is_none())
            {
                sample.completed = Some(event.sequence);
                // Observed immediately after the Step carrying BackCompleted.
                sample.time.committed_ns = Some(end_ns);
            }
        }
        Some(())
    }
}
