use std::mem::{size_of, MaybeUninit};
use windows_sys::Win32::System::{
    Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_RESERVE, PAGE_GUARD},
    Threading::GetCurrentThreadStackLimits,
};

use super::{WorkerBackingObservation, WorkerFailure};

pub(super) fn stack_observation(charged: u32) -> Result<WorkerBackingObservation, WorkerFailure> {
    let mut low = 0;
    let mut high = 0;
    // SAFETY: Both outputs are distinct writable addresses.
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    let marker = &low as *const usize as usize;
    if !(low..high).contains(&marker) {
        return Err(WorkerFailure::Profile);
    }
    let first = query(marker)?;
    let base = first.AllocationBase as usize;
    let reserved = high.checked_sub(base).ok_or(WorkerFailure::Profile)?;
    if base == 0 || base > low || reserved > charged as usize {
        return Err(WorkerFailure::Profile);
    }

    // Commit can grow within the reservation. Account for the full reservation
    // now, and count the observed guard once within that total.
    let mut address = base;
    let mut guard_bytes = 0usize;
    for _ in 0..8 {
        let region = query(address)?;
        let end = address
            .checked_add(region.RegionSize)
            .ok_or(WorkerFailure::Profile)?;
        if region.BaseAddress as usize != address
            || region.AllocationBase as usize != base
            || !matches!(region.State, MEM_COMMIT | MEM_RESERVE)
            || end <= address
            || end > high
        {
            return Err(WorkerFailure::Profile);
        }
        if region.Protect & PAGE_GUARD != 0 {
            guard_bytes += region.RegionSize;
        }
        if end == high && guard_bytes != 0 {
            return Ok(WorkerBackingObservation {
                stack_bytes: reserved - guard_bytes,
                guard_bytes,
                charged_bytes: charged,
            });
        }
        address = end;
    }
    Err(WorkerFailure::Profile)
}

fn query(address: usize) -> Result<MEMORY_BASIC_INFORMATION, WorkerFailure> {
    let mut region = MaybeUninit::<MEMORY_BASIC_INFORMATION>::uninit();
    let bytes = size_of::<MEMORY_BASIC_INFORMATION>();
    // SAFETY: VirtualQuery observes the address without dereferencing it and
    // writes at most the provided output size.
    if unsafe { VirtualQuery(address as _, region.as_mut_ptr(), bytes) } != bytes {
        return Err(WorkerFailure::Profile);
    }
    // SAFETY: The full structure was written by VirtualQuery.
    Ok(unsafe { region.assume_init() })
}
