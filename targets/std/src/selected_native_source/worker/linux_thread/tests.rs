use super::*;
use crate::selected_native_source::worker::{
    NativeReadContext, NativeSourceWorkerProvider, NativeWorker,
};
use std::time::{Duration, Instant};
fn budget() -> NativeWorkerBudget {
    NativeWorkerBudget {
        requested_stack_bytes: 2 * 1024 * 1024,
        maximum_stack_mapping_bytes: 2 * 1024 * 1024 + 64 * 1024,
        capture_timeout: Duration::from_secs(3),
        cancellation_timeout: Duration::from_millis(250),
    }
}
struct Provider {
    dropped: Arc<AtomicBool>,
    mode: u8,
}
impl Drop for Provider {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Release);
    }
}
// SAFETY: CPU fixture only, no external effects/borrows; bounded read honors
// cancellation except mode2 which deliberately violates no-unwind for Lost proof.
unsafe impl NativeSourceWorkerProvider for Provider {
    fn read(
        &mut self,
        input: &[u8],
        output: &mut [u8],
        context: &NativeReadContext<'_>,
    ) -> Result<usize, WorkerFailure> {
        if self.mode == 3 {
            let allocations = crate::allocation_probe::begin();
            let current = std::thread::current();
            std::hint::black_box((current.id(), current.name()));
            drop(current);
            let count = allocations.finish().to_le_bytes();
            output[..count.len()].copy_from_slice(&count);
            return Ok(count.len());
        }
        if self.mode == 2 {
            panic!("deliberate provider panic");
        }
        if self.mode == 1 {
            while !context.should_stop() {
                std::hint::spin_loop();
            }
            return Err(WorkerFailure::Cancelled);
        }
        output[..input.len()].copy_from_slice(input);
        Ok(input.len())
    }
}
fn spawn(mode: u8) -> (NativeWorker, Arc<AtomicBool>) {
    let dropped = Arc::new(AtomicBool::new(false));
    let worker = match NativeWorker::spawn(
        Box::new(Provider {
            dropped: dropped.clone(),
            mode,
        }),
        budget(),
        8,
        8,
    ) {
        Ok(worker) => worker,
        Err((_, error)) => panic!("native startup: {error:?}"),
    };
    (worker, dropped)
}
#[test]
fn linux_owned_stack_ignores_cached_larger_pthread_mapping() {
    const CHILD: &str = "CONDUIT_NATIVE_STACK_CUSTODY_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "linux_owned_stack_ignores_cached_larger_pthread_mapping",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout
            .lines()
            .any(|line| line.starts_with("test result: ok. 1 passed; 0 failed;")));
        print!("{stdout}");
        return;
    }
    std::thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(|| ())
        .unwrap()
        .join()
        .unwrap();
    let (mut worker, dropped) = spawn(0);
    let observed = worker.observation();
    assert_eq!(
        observed.stack_bytes,
        budget().requested_stack_bytes as usize
    );
    assert!(observed.guard_bytes > 0);
    assert!(
        observed.stack_bytes + observed.guard_bytes
            <= budget().maximum_stack_mapping_bytes as usize
    );
    println!(
        "owned native stack={} guard={} maximum={}",
        observed.stack_bytes,
        observed.guard_bytes,
        budget().maximum_stack_mapping_bytes
    );
    assert_eq!(worker.submit(&[0; 9]), Err(WorkerFailure::Profile));
    let generation = worker.submit(b"exact").unwrap();
    assert_eq!(worker.submit(b"busy"), Err(WorkerFailure::Busy));
    let until = Instant::now() + Duration::from_secs(3);
    let mut output = [0; 8];
    loop {
        if let Some(result) = worker.poll(generation, &mut output).unwrap() {
            assert_eq!(result, Ok(5));
            break;
        }
        assert!(Instant::now() < until);
        std::thread::yield_now();
    }
    assert_eq!(&output[..5], b"exact");
    drop(worker);
    assert!(dropped.load(Ordering::Acquire));
}
#[test]
fn owned_thread_unwind_and_mapping_limit_preserve_join_custody() {
    let mut short = budget();
    short.maximum_stack_mapping_bytes = short.requested_stack_bytes;
    assert!(matches!(
        Thread::spawn(short, |_| panic!("must not start")),
        Err(WorkerFailure::Profile)
    ));
    let thread = Thread::spawn(budget(), |_| panic!("bounded unwind")).unwrap();
    assert!(thread.join().is_err());
}
#[test]
fn native_cancellation_and_provider_panic_retain_ordinary_worker_outcomes() {
    for mode in [1, 2] {
        let (mut worker, dropped) = spawn(mode);
        let generation = worker.submit(b"x").unwrap();
        if mode == 1 {
            worker.cancel();
        }
        let until = Instant::now() + Duration::from_secs(3);
        let mut output = [0; 8];
        loop {
            if let Some(result) = worker.poll(generation, &mut output).unwrap() {
                assert_eq!(
                    result,
                    Err(if mode == 1 {
                        WorkerFailure::Cancelled
                    } else {
                        WorkerFailure::Lost
                    })
                );
                break;
            }
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
        drop(worker);
        assert!(dropped.load(Ordering::Acquire));
    }
}

#[test]
fn owned_mapping_has_separate_inaccessible_guard() {
    let stack = Stack::prepare(budget()).unwrap();
    let mappings = std::fs::read_to_string("/proc/self/maps").unwrap();
    let protection = |address: usize| {
        mappings
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                let range = fields.next()?;
                let (start, end) = range.split_once('-')?;
                let start = usize::from_str_radix(start, 16).ok()?;
                let end = usize::from_str_radix(end, 16).ok()?;
                (start <= address && address < end).then(|| fields.next().unwrap())
            })
            .unwrap()
    };
    assert_eq!(protection(stack.address - 1), "---p");
    assert_eq!(protection(stack.address), "rw-p");
    assert_eq!(stack.bytes, budget().requested_stack_bytes as usize);
}

#[test]
fn native_thread_metadata_is_prepared_before_provider_read() {
    let (mut worker, dropped) = spawn(3);
    let generation = worker.submit(b"metadata").unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    let mut output = [0xff; 8];
    loop {
        if let Some(result) = worker.poll(generation, &mut output).unwrap() {
            let length = result.unwrap();
            assert_eq!(length, std::mem::size_of::<usize>());
            assert!(output[..length].iter().all(|byte| *byte == 0));
            break;
        }
        assert!(Instant::now() < until);
        std::thread::yield_now();
    }
    drop(worker);
    assert!(dropped.load(Ordering::Acquire));
}
