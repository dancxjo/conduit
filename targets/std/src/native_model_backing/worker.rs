//! Dedicated finite native execution domain; no Conduit scheduler or Gear adapter.
mod linux;
mod ort_api;
use super::Layout;
use super::{
    protocol::{self, Bootstrap, Prepared},
    BackingRole, BackingSpan, NativeBackingRefusal,
};
pub(super) use linux::Snapshot;
pub(super) use ort_api::file_digest;
use std::io::{Read, Write};
pub fn worker_main() -> Result<(), NativeBackingRefusal> {
    if std::env::args().nth(1).as_deref() == Some("--prove") {
        return super::proof::prove_from_environment();
    }
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 1);
        libc::mallopt(libc::M_MMAP_MAX, 0);
        libc::mallopt(libc::M_TRIM_THRESHOLD, -1);
    }
    let bootstrap: Bootstrap = protocol::receive(&mut std::io::stdin())?;
    bootstrap.profile.validate()?;
    bootstrap.grant.validate()?;
    let (layout, graph) = protocol::receive_graph(&mut std::io::stdin(), bootstrap.graph_sha256)?;
    let original = 0u8;
    let snapshot = Snapshot::capture(std::process::id())?;
    let (start, end) = snapshot.stack_at((&original as *const u8) as u64)?;
    drop(snapshot);
    let limit = libc::rlimit {
        rlim_cur: end - start,
        rlim_max: end - start,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_STACK, &limit) } != 0 {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    let stack = guarded_stack()?;
    let context = Box::new(WorkerContext {
        layout,
        bootstrap,
        graph,
        stack,
    });
    let context = Box::into_raw(context);
    // One process, one thread. The context is moved to a fixed guarded stack and
    // never returns onto the original startup stack.
    unsafe {
        CONTEXT = context;
    }
    // SAFETY: the guarded mapping is exclusively owned by this worker
    // and entry exits the process instead of returning to its caller.
    unsafe { enter_stack(stack, entry) }
}

fn guarded_stack() -> Result<BackingSpan, NativeBackingRefusal> {
    let stack_bytes = super::profile::STACK_BYTES;
    let guard = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            stack_bytes + 8192,
            libc::PROT_NONE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    if guard == libc::MAP_FAILED {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    let stack = unsafe { guard.cast::<u8>().add(4096) };
    if unsafe {
        libc::mprotect(
            stack.cast(),
            stack_bytes,
            libc::PROT_READ | libc::PROT_WRITE,
        )
    } != 0
    {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    unsafe { std::ptr::write_bytes(stack, 0, stack_bytes) };
    Ok(BackingSpan {
        start: stack as u64,
        end: stack as u64 + stack_bytes as u64,
        role: BackingRole::ExecutionStack,
    })
}

// SAFETY: stack must be the unaliased writable mapping from guarded_stack.
// The entry point must never unwind or return across the context switch.
unsafe fn enter_stack(
    stack: BackingSpan,
    entry: extern "C" fn(),
) -> Result<(), NativeBackingRefusal> {
    let mut machine = unsafe { std::mem::zeroed::<libc::ucontext_t>() };
    if unsafe { libc::getcontext(&mut machine) } != 0 {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    machine.uc_stack.ss_sp = stack.start as *mut libc::c_void;
    machine.uc_stack.ss_size = (stack.end - stack.start) as usize;
    machine.uc_link = std::ptr::null_mut();
    unsafe {
        libc::makecontext(&mut machine, entry, 0);
        libc::setcontext(&machine);
    }
    Err(NativeBackingRefusal::BackingPreparation)
}
struct WorkerContext {
    layout: Layout,
    bootstrap: Bootstrap,
    graph: Vec<u8>,
    stack: BackingSpan,
}
static mut FROZEN: bool = false;
static mut CONTEXT: *mut WorkerContext = std::ptr::null_mut();
extern "C" fn entry() {
    let context = unsafe { &mut *CONTEXT };
    match prepare_and_run(context) {
        Ok(()) => unsafe { libc::_exit(0) },
        Err(error) => {
            if unsafe { FROZEN } {
                unsafe { libc::_exit(6) }
            };
            let _ = protocol::send(&mut std::io::stdout(), &Prepared::Refused(error));
            unsafe { libc::_exit(1) }
        }
    }
}
fn prepare_and_run(context: &WorkerContext) -> Result<(), NativeBackingRefusal> {
    if std::fs::read_dir("/proc/self/task")
        .map_err(|_| NativeBackingRefusal::Io)?
        .count()
        != 1
    {
        return Err(NativeBackingRefusal::UnsupportedProfile);
    }
    let layout = context.layout;
    let mut request = protocol::request::prepare(layout.wire_bytes())?;
    let regions = layout.tensor_regions()?;
    let (io, io_span) = regions.map_for_worker()?;
    let mut native = unsafe {
        ort_api::NativeSession::prepare(
            &context.bootstrap.profile,
            &context.graph,
            layout,
            io.cast(),
        )
    }?;
    let warm = [
        0x15, 0x21, 0x80, 0x40, 0x37, 0x12, 0x20, 0xc0, 0x13, 0x67, 0x30, 0x40, 0, 0, 0, 0,
    ];
    for &width in layout.widths() {
        if layout == Layout::Window {
            let observed = native.infer(&request[5..])?;
            if !layout.valid_output(observed) {
                return Err(NativeBackingRefusal::InvalidOutput);
            }
            continue;
        }
        let observed = native.infer(&warm[..layout.payload_bytes(width)])?;
        if observed.len() != layout.output_payload_bytes(layout.output_width(width))
            || (0..layout.outputs().len()).any(|i| {
                let expected = &warm[layout.active_range(layout.source_index(i), width)];
                observed[layout.output_range(i, layout.output_width(width))]
                    .chunks_exact(expected.len())
                    .any(|v| v != expected)
            })
        {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
    }
    // A full window needs more transient CPU workspace than the scalar
    // layouts. Seed before the ledger snapshot, validation and syscall seal.
    let seed_bytes = if layout == Layout::Window {
        4 * 1024 * 1024
    } else {
        super::profile::HEAP_SEED_BYTES
    };
    let mut seed = Vec::new();
    seed.try_reserve_exact(seed_bytes)
        .map_err(|_| NativeBackingRefusal::BackingPreparation)?;
    seed.resize(seed_bytes, 0u8);
    drop(seed);
    if std::fs::read_dir("/proc/self/task")
        .map_err(|_| NativeBackingRefusal::Io)?
        .count()
        != 1
    {
        return Err(NativeBackingRefusal::UnsupportedProfile);
    }
    let snapshot = Snapshot::capture(std::process::id())?;
    let ledger = snapshot.ledger(layout.backing_profile(), io_span, context.stack)?;
    ledger.validate(context.bootstrap.grant)?;
    unsafe { snapshot.prefault() };
    // Prepare serialization before freeze; fixed execution buffers are stack-owned.
    let ready = serde_json::to_vec(&Prepared::Ready(Box::new(ledger)))
        .map_err(|_| NativeBackingRefusal::Protocol)?;
    if ready.len() > protocol::MAX_FRAME {
        return Err(NativeBackingRefusal::Protocol);
    }
    linux::freeze()?;
    unsafe {
        FROZEN = true;
    }
    let mut output = std::io::stdout();
    output
        .write_all(&(ready.len() as u32).to_le_bytes())
        .and_then(|()| output.write_all(&ready))
        .and_then(|()| output.flush())
        .map_err(|_| NativeBackingRefusal::Io)?;
    let mut input = std::io::stdin();
    let mut ack = [0u8; 1];
    input
        .read_exact(&mut ack)
        .map_err(|_| NativeBackingRefusal::Io)?;
    if ack != *b"G" {
        unsafe { libc::_exit(2) }
    }
    for sequence in 1..=context.bootstrap.profile.maximum_calls {
        input
            .read_exact(&mut request)
            .map_err(|_| NativeBackingRefusal::Io)?;
        if request[0] == 0 {
            unsafe { libc::_exit(0) }
        }
        if request[0] == 2 {
            let bytes = (ledger_private_capacity(&snapshot)? as usize)
                .checked_mul(2)
                .ok_or(NativeBackingRefusal::Capacity)?;
            let p = unsafe { libc::malloc(bytes) };
            if p.is_null() {
                unsafe { libc::_exit(7) }
            };
            unsafe {
                std::ptr::write_volatile(p.cast::<u8>(), 1);
                libc::_exit(8)
            }
        }
        let Ok(body) = protocol::request::payload(&request, u32::from(sequence)) else {
            unsafe { libc::_exit(3) }
        };
        let payload = layout.unpack(body)?;
        let result = native.infer(payload)?;
        if result.len()
            != layout.output_payload_bytes(layout.output_width(layout.width_for(payload.len())?))
        {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        protocol::reply::send(
            &mut output,
            u32::from(sequence),
            result,
            layout == Layout::Sequence,
        )?;
        input
            .read_exact(&mut ack)
            .map_err(|_| NativeBackingRefusal::Io)?;
        if ack != *b"C" {
            unsafe { libc::_exit(5) }
        }
    }
    unsafe { libc::_exit(0) }
}

fn ledger_private_capacity(snapshot: &Snapshot) -> Result<u64, NativeBackingRefusal> {
    snapshot.private_capacity()
}
