use super::{WorkerBackingObservation, WorkerFailure};

unsafe extern "C" {
    fn conduit_macos_stack_observation(stack: *mut usize, guard: *mut usize) -> i32;
}

pub(super) fn stack_observation(charged: u32) -> Result<WorkerBackingObservation, WorkerFailure> {
    let mut stack_bytes = 0;
    let mut guard_bytes = 0;
    // SAFETY: The adapter only inspects this thread and writes to these two
    // initialized, non-aliasing counters upon a successful observation.
    let result = unsafe { conduit_macos_stack_observation(&mut stack_bytes, &mut guard_bytes) };
    if result != 0 {
        return Err(WorkerFailure::Profile);
    }
    Ok(WorkerBackingObservation {
        stack_bytes,
        guard_bytes,
        charged_bytes: charged,
    })
}
