//! One worker's exact Linux stack mapping, retained until pthread termination.
//! Supplied stacks bypass pthread's larger-stack cache; this is cooperative
//! mapping custody, not confinement of the provider or whole-process memory.
use super::{NativeWorkerBudget, WorkerFailure};
use std::{
    ptr::NonNull,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub(super) struct Stack {
    mapping: NonNull<libc::c_void>,
    length: usize,
    pub(super) address: usize,
    pub(super) bytes: usize,
    pub(super) guard: usize,
}
// SAFETY: mapping is exclusively owned and never accessed as Rust values. The
// owner transfers to the joining thread and unmaps only after pthread_join.
unsafe impl Send for Stack {}
impl Stack {
    #[cfg(test)]
    fn prepare(budget: NativeWorkerBudget) -> Result<Self, WorkerFailure> {
        Self::map(
            budget.requested_stack_bytes,
            budget.maximum_stack_mapping_bytes,
        )
    }

    fn map(
        requested_stack_bytes: u32,
        maximum_stack_mapping_bytes: u32,
    ) -> Result<Self, WorkerFailure> {
        // SAFETY: sysconf has no pointer arguments.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let guard = usize::try_from(page).map_err(|_| WorkerFailure::Profile)?;
        let bytes = requested_stack_bytes as usize;
        let length = bytes.checked_add(guard).ok_or(WorkerFailure::Profile)?;
        if guard == 0
            || !bytes.is_multiple_of(guard)
            || length > maximum_stack_mapping_bytes as usize
        {
            return Err(WorkerFailure::Profile);
        }
        // SAFETY: anonymous private mapping; no existing memory is replaced.
        let pointer = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if pointer == libc::MAP_FAILED {
            return Err(WorkerFailure::Lost);
        }
        let Some(mapping) = NonNull::new(pointer) else {
            // SAFETY: even an unusable zero-address mmap result is ours.
            unsafe {
                libc::munmap(pointer, length);
            }
            return Err(WorkerFailure::Lost);
        };
        let address = pointer as usize + guard;
        let stack = Self {
            mapping,
            length,
            address,
            bytes,
            guard,
        };
        // SAFETY: page-aligned usable suffix within this owned mapping. The
        // preceding page remains inaccessible for the complete thread lifetime.
        if unsafe { libc::mprotect(address as *mut _, bytes, libc::PROT_READ | libc::PROT_WRITE) }
            != 0
        {
            return Err(WorkerFailure::Lost);
        }
        Ok(stack)
    }
}
impl Drop for Stack {
    fn drop(&mut self) {
        // SAFETY: only a never-started or successfully joined thread releases it.
        unsafe {
            libc::munmap(self.mapping.as_ptr(), self.length);
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct StackWitness {
    pub(super) address: usize,
    pub(super) bytes: usize,
    pub(super) guard: usize,
}
struct Start<F> {
    run: F,
    finished: Arc<AtomicBool>,
    panicked: Arc<AtomicBool>,
    witness: StackWitness,
}
extern "C" fn entry<F: FnOnce(StackWitness) + Send + 'static>(
    raw: *mut libc::c_void,
) -> *mut libc::c_void {
    // SAFETY: pthread_create receives exactly one Box<Start<F>> on success;
    // this entry consumes it exactly once, with no borrow into caller storage.
    let start = unsafe { Box::from_raw(raw.cast::<Start<F>>()) };
    let Start {
        run,
        finished,
        panicked,
        witness,
    } = *start;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // Foreign pthreads lazily create Rust's Thread/ID/parker owner. Do this
        // during preparation, before serve publishes ready or invokes a read.
        // No park/unpark token is changed; panic machinery is not exercised.
        let current = std::thread::current();
        let _ = (current.id(), current.name());
        run(witness);
    }));
    panicked.store(result.is_err(), Ordering::Release);
    finished.store(true, Ordering::Release);
    std::ptr::null_mut()
}
pub(crate) struct Thread {
    thread: Option<libc::pthread_t>,
    stack: Option<Stack>,
    finished: Arc<AtomicBool>,
    panicked: Arc<AtomicBool>,
}
/// A worker panic still proves termination when pthread_join succeeded.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OwnedLinuxThreadJoinFailure {
    Panicked,
    TerminationUnknown,
}

impl Thread {
    pub(crate) const STARTUP_CONTROL_MAX_BYTES: usize = 1024;
    pub(super) fn spawn<F: FnOnce(StackWitness) + Send + 'static>(
        budget: NativeWorkerBudget,
        run: F,
    ) -> Result<Self, WorkerFailure> {
        Self::spawn_bounded(
            budget.requested_stack_bytes,
            budget.maximum_stack_mapping_bytes,
            run,
        )
    }

    pub(crate) fn spawn_bounded<F: FnOnce(StackWitness) + Send + 'static>(
        requested_stack_bytes: u32,
        maximum_stack_mapping_bytes: u32,
        run: F,
    ) -> Result<Self, WorkerFailure> {
        // With pinned Rust 1.98.1 on Linux, unnamed Thread metadata consists of
        // Option<CString>, ThreadId, a futex parker, and two Arc counters. Their
        // individually alignment-rounded sizes conservatively bound its System
        // allocation (not visible to the Rust global-allocation test probe).
        // This is not an allowance for arbitrary runtime TLS or libc arenas.
        let rust_thread_metadata = (std::mem::size_of::<Option<std::ffi::CString>>()
            + std::mem::size_of::<std::thread::ThreadId>()
            + std::mem::size_of::<std::sync::atomic::AtomicU32>()
            + 2 * std::mem::size_of::<usize>()
            + 5 * std::mem::align_of::<usize>())
        .max(64);
        // New metadata/start packet/handles and three Arc headers/payloads fit
        // the existing 1024-byte coordination margin checked by serve.
        if rust_thread_metadata
            + std::mem::size_of::<Start<F>>()
            + std::mem::size_of::<Self>()
            + 3 * (2 * std::mem::size_of::<usize>() + std::mem::size_of::<AtomicBool>())
            > Self::STARTUP_CONTROL_MAX_BYTES
        {
            return Err(WorkerFailure::Profile);
        }
        let stack = Stack::map(requested_stack_bytes, maximum_stack_mapping_bytes)?;
        let finished = Arc::new(AtomicBool::new(false));
        let panicked = Arc::new(AtomicBool::new(false));
        let start = Box::new(Start {
            run,
            finished: Arc::clone(&finished),
            panicked: Arc::clone(&panicked),
            witness: StackWitness {
                address: stack.address,
                bytes: stack.bytes,
                guard: stack.guard,
            },
        });
        let mut attributes = std::mem::MaybeUninit::<libc::pthread_attr_t>::uninit();
        // SAFETY: attributes is initialized before use and destroyed once; the
        // stack owner stays here until create fails or moves into Thread.
        unsafe {
            if libc::pthread_attr_init(attributes.as_mut_ptr()) != 0 {
                return Err(WorkerFailure::Profile);
            }
            let mut attributes = attributes.assume_init();
            let configured = libc::pthread_attr_setguardsize(&mut attributes, 0) == 0
                && libc::pthread_attr_setstack(
                    &mut attributes,
                    stack.address as *mut _,
                    stack.bytes,
                ) == 0;
            if !configured {
                libc::pthread_attr_destroy(&mut attributes);
                return Err(WorkerFailure::Profile);
            }
            let raw = Box::into_raw(start);
            let mut thread = std::mem::MaybeUninit::<libc::pthread_t>::uninit();
            let created =
                libc::pthread_create(thread.as_mut_ptr(), &attributes, entry::<F>, raw.cast());
            libc::pthread_attr_destroy(&mut attributes);
            if created != 0 {
                drop(Box::from_raw(raw));
                return Err(WorkerFailure::Lost);
            }
            Ok(Self {
                thread: Some(thread.assume_init()),
                stack: Some(stack),
                finished,
                panicked,
            })
        }
    }
    pub(crate) fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
    #[cfg(test)]
    pub(crate) fn stack_mapping_bytes(&self) -> Option<usize> {
        self.stack.as_ref().map(|stack| stack.length)
    }

    fn join_inner(&mut self) -> Result<(), OwnedLinuxThreadJoinFailure> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        // SAFETY: this is the sole join owner, never called from that worker.
        if unsafe { libc::pthread_join(thread, std::ptr::null_mut()) } != 0 {
            // Unknown termination cannot authorize unmapping a potentially live
            // stack. Preserve it rather than fabricating released custody.
            if let Some(stack) = self.stack.take() {
                std::mem::forget(stack);
            }
            return Err(OwnedLinuxThreadJoinFailure::TerminationUnknown);
        }
        self.stack.take();
        if self.panicked.load(Ordering::Acquire) {
            Err(OwnedLinuxThreadJoinFailure::Panicked)
        } else {
            Ok(())
        }
    }
    pub(super) fn join(self) -> Result<(), ()> {
        self.join_with_status().map_err(|_| ())
    }

    pub(crate) fn join_with_status(mut self) -> Result<(), OwnedLinuxThreadJoinFailure> {
        self.join_inner()
    }
}
impl Drop for Thread {
    fn drop(&mut self) {
        let _ = self.join_inner();
    }
}

/// Compare independent pthread metadata with the retained mmap witness. pthread
/// reports no guard for caller-supplied storage; our PROT_NONE page is separate.
pub(super) fn observation(
    charged: u32,
    stack: StackWitness,
) -> Result<super::WorkerBackingObservation, WorkerFailure> {
    let mut attributes = std::mem::MaybeUninit::<libc::pthread_attr_t>::uninit();
    // SAFETY: inspect current thread's attributes and destroy initialized owner.
    unsafe {
        if libc::pthread_getattr_np(libc::pthread_self(), attributes.as_mut_ptr()) != 0 {
            return Err(WorkerFailure::Profile);
        }
        let mut attributes = attributes.assume_init();
        let (mut address, mut bytes, mut guard) = (std::ptr::null_mut(), 0, 0);
        let valid = libc::pthread_attr_getstack(&attributes, &mut address, &mut bytes) == 0
            && libc::pthread_attr_getguardsize(&attributes, &mut guard) == 0;
        libc::pthread_attr_destroy(&mut attributes);
        if !valid || address as usize != stack.address || bytes != stack.bytes || guard != 0 {
            return Err(WorkerFailure::Profile);
        }
        Ok(super::WorkerBackingObservation {
            stack_bytes: bytes,
            guard_bytes: stack.guard,
            charged_bytes: charged,
        })
    }
}

#[cfg(test)]
#[path = "linux_thread/tests.rs"]
mod tests;
