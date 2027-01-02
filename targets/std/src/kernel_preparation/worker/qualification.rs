//! Test-only Linux clocks around the real worker command. No barriers,
//! replacement Backs, busy waits, or timing-based dispatch.
use super::*;
use conduit_observatory::lane_evidence::WorkerInterval;
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub(crate) consumed: u32,
    pub(crate) node: conduit_kernel::NodeId,
    pub(crate) time: WorkerInterval,
    pub(crate) cpus: (i32, i32),
}
#[derive(Default)]
pub(crate) struct Trace {
    pub(crate) steps: [Option<Sample>; 16],
    pub(crate) completions: usize,
    pub(crate) takes: usize,
    pub(crate) short_reads: usize,
    // Closed numeric profile limits. Keep only one item per original Cord
    // and at most two bound presentation requests. No growth during Play.
    pub(crate) cuts: [Crossing; 8],
    pub(crate) taken: [Option<(conduit_kernel::NodeId, conduit_kernel::RequestId, u64)>; 2],
    pub(crate) acks: [Option<(conduit_kernel::NodeId, conduit_kernel::RequestId, u64, u64)>; 2],
    pub(crate) tid: i32,
    pub(crate) commands: u64,
    pub(crate) first: u64,
    pub(crate) last: u64,
    pub(crate) busy: u64,
    pub(crate) thread_cpu: u64,
    exit_before: Option<usize>,
}
std::thread_local! {
    pub(crate) static EXIT_BEFORE:Cell<Option<usize>> = const { Cell::new(None) };
    pub(crate) static RECORD:RefCell<Option<Vec<Trace>>> = const { RefCell::new(None) };
}

fn now(clock: libc::clockid_t) -> u64 {
    // SAFETY: local writable storage and Linux POSIX clocks only.
    unsafe {
        let mut value = std::mem::zeroed();
        assert_eq!(libc::clock_gettime(clock, &mut value), 0);
        (value.tv_sec as u64) * 1_000_000_000 + value.tv_nsec as u64
    }
}

#[derive(Default)]
pub(crate) struct Crossing {
    pub(crate) offer: Option<(u64, usize, u64)>,
    pub(crate) admitted: Option<(u64, u64)>,
    pub(crate) delivered: Option<(u64, u64)>,
}

#[derive(Clone, Copy)]
enum Operation {
    Offer(CordId),
    Admit(CordId),
    Delivered(CordId, u64),
    Complete(conduit_kernel::NodeId, conduit_kernel::RequestId),
    Other,
}

pub(super) struct Start {
    tid: i32,
    cpu: i32,
    wall: u64,
    thread: u64,
    prior: Option<u32>,
    op: Operation,
}
impl Trace {
    pub(super) fn enabled() -> Option<Self> {
        RECORD.with_borrow(|v| v.is_some()).then(|| Self {
            exit_before: EXIT_BEFORE.get(),
            ..Self::default()
        })
    }
    pub(super) fn lost(&self, cmd: &Command) -> bool {
        matches!(cmd, Command::CompletePresentation(..))
            && self.exit_before == Some(self.completions)
    }
    pub(super) fn start(
        &self,
        cmd: &Command,
        kernel: Option<&PreparedRegionKernel>,
    ) -> Option<Start> {
        let op = match *cmd {
            Command::Install(_) | Command::Start => return None,
            Command::Offer(cord) => Operation::Offer(cord),
            Command::Admit { cord, .. } => Operation::Admit(cord),
            Command::Delivered { cord, sequence } => Operation::Delivered(cord, sequence),
            Command::CompletePresentation(node, id) => Operation::Complete(node, id),
            _ => Operation::Other,
        };
        let prior = if matches!(cmd, Command::Step) {
            kernel
                .and_then(|k| k.retained_signs().next_back())
                .map(|e| e.sequence)
        } else {
            None
        };
        // SAFETY: Linux thread and CPU queries take no arguments.
        let (tid, cpu) = unsafe { (libc::gettid(), libc::sched_getcpu()) };
        Some(Start {
            tid,
            cpu,
            prior,
            op,
            wall: now(libc::CLOCK_MONOTONIC),
            thread: now(libc::CLOCK_THREAD_CPUTIME_ID),
        })
    }
    pub(super) fn end(
        &mut self,
        start: Option<Start>,
        reply: Option<Result<WorkerReply, WorkerError>>,
        kernel: Option<&PreparedRegionKernel>,
    ) {
        let Some(Start {
            tid,
            cpu,
            wall: start_ns,
            thread,
            prior,
            op,
        }) = start
        else {
            return;
        };
        let cpu_ns = now(libc::CLOCK_THREAD_CPUTIME_ID) - thread;
        let end_ns = now(libc::CLOCK_MONOTONIC);
        // SAFETY: a CPU endpoint snapshot, not an affinity claim.
        let cpus = (cpu, unsafe { libc::sched_getcpu() });
        if self.commands == 0 {
            self.tid = tid;
            self.first = start_ns;
        }
        assert_eq!(self.tid, tid);
        self.last = end_ns;
        self.commands += 1;
        self.busy += end_ns - start_ns;
        self.thread_cpu += cpu_ns;
        let Some(Ok(reply)) = reply else { return };
        match (op, reply) {
            (
                Operation::Offer(cord),
                WorkerReply::Offer {
                    sequence: Some(seq),
                    bytes,
                },
            ) => {
                assert!(self.cuts[usize::from(cord.0)]
                    .offer
                    .replace((seq, bytes, end_ns))
                    .is_none());
            }
            (
                Operation::Admit(cord),
                WorkerReply::Ingress(RemoteIngressOutcome::Accepted { sequence }),
            ) => {
                assert!(self.cuts[usize::from(cord.0)]
                    .admitted
                    .replace((sequence, end_ns))
                    .is_none());
            }
            (Operation::Delivered(cord, seq), WorkerReply::Delivered) => {
                assert!(self.cuts[usize::from(cord.0)]
                    .delivered
                    .replace((seq, end_ns))
                    .is_none());
            }
            (Operation::Complete(node, id), WorkerReply::Presented) => {
                self.acks[self.completions] = Some((node, id, start_ns, end_ns));
                self.completions += 1;
            }
            (_, WorkerReply::Presentation(Some(r))) => {
                self.taken[self.takes] = Some((r.node, r.request, end_ns));
                self.takes += 1;
            }
            (_, WorkerReply::Step(SchedulerStatus::Progress { node })) => {
                // The transform consumes its Value in a Progress Step. Its
                // later BackCompleted Step merely closes the stream.
                let Some(event) = kernel.unwrap().retained_signs().find(|e| {
                    prior.is_none_or(|seq| e.sequence > seq)
                        && e.node == node
                        && e.kind == conduit_kernel::KernelEventKind::ValueConsumed
                }) else {
                    return;
                };
                let time = WorkerInterval {
                    tid,
                    start_ns,
                    end_ns,
                    cpu_ns,
                    committed_ns: None,
                };
                *self
                    .steps
                    .iter_mut()
                    .find(|s| s.is_none())
                    .expect("step capture full") = Some(Sample {
                    node,
                    time,
                    cpus,
                    consumed: event.sequence,
                });
            }
            _ => (),
        }
    }
    pub(super) fn retire(self) {
        RECORD.with_borrow_mut(|r| {
            let records = r.as_mut().unwrap();
            assert!(records.len() < records.capacity());
            records.push(self);
        });
    }
}

#[test]
fn unread_error_survives_stop() {
    let mut worker = InitializedRegionWorker::spawn(2 * 1024 * 1024, 16384).unwrap();
    worker.use_synchronous_mailbox();
    worker.step().unwrap();
    let (guard, timeout) = worker
        .control
        .changed
        .wait_timeout_while(
            worker.mailbox().unwrap(),
            std::time::Duration::from_secs(5),
            |s| s.reply.is_none(),
        )
        .unwrap();
    assert!(!timeout.timed_out());
    assert_eq!(guard.reply, Some(Err(WorkerError::NotInstalled)));
    drop(guard);
    let retired = worker.shutdown().unwrap();
    assert_eq!(retired.failure, Some(WorkerError::NotInstalled));
    assert!(retired.cancellation.is_none());
}
