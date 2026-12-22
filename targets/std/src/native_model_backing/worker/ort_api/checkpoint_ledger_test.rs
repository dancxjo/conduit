//! Test-only memory contract. Report actual process mappings, with no
//! production offer or prefault claim for the multithreaded test harness.
use super::{linux::Snapshot, protocol, NativeBackingGrant, NativeBackingRefusal, LIMIT};
use crate::native_model_backing::{regions::TensorRegions, BackingRole, BackingSpan};
use std::io::{Read, Write};

const PROFILE: &str = "proof/frozen-variable-f32@1";
#[repr(C)]
pub(super) struct Inputs {
    pub tokens: [i64; 1024],
    pub length: [i64; 1],
    pub scales: [f32; 3],
}
fn regions() -> TensorRegions {
    TensorRegions::new(std::mem::size_of::<Inputs>(), LIMIT * 4).unwrap()
}

pub(super) fn map() -> (&'static mut Inputs, &'static mut [f32], BackingSpan) {
    let regions = regions();
    let (base, span) = regions.map_for_worker().unwrap();
    // SAFETY: the worker owns this zero-initialized, page-aligned mapping
    // until process exit. The aligned output starts beyond the full input.
    unsafe {
        let input = &mut *base.cast::<Inputs>();
        let output =
            std::slice::from_raw_parts_mut(base.add(regions.output_start()).cast::<f32>(), LIMIT);
        output.fill(f32::NAN);
        (input, output, span)
    }
}

pub(super) fn freeze(pipe: &mut std::fs::File, grant: NativeBackingGrant, io: BackingSpan) {
    let marker = 0u8;
    let snapshot = Snapshot::capture(std::process::id()).unwrap();
    let (start, end) = snapshot
        .stack_at(std::ptr::addr_of!(marker) as u64)
        .unwrap();
    let stack = BackingSpan {
        start,
        end,
        role: BackingRole::ExecutionStack,
    };
    let ledger = snapshot.ledger(PROFILE, io, stack).unwrap();
    eprintln!(
        "private={} fixed_io={} stack={} shared={} fixed={}",
        ledger.private_bytes,
        ledger.fixed_io_bytes,
        ledger.execution_stack_bytes,
        ledger.shared_pool.capacity_bytes,
        ledger.image_mapping_bytes + ledger.other_mapping_bytes
    );
    ledger.validate_for(grant, PROFILE, regions()).unwrap();
    let mut ready = Vec::new();
    protocol::send(&mut ready, &protocol::Prepared::Ready(Box::new(ledger))).unwrap();
    super::linux::freeze().unwrap();
    pipe.write_all(&ready).unwrap();
    let mut go = [0];
    pipe.read_exact(&mut go).unwrap();
    assert_eq!(go, *b"G");
}

pub(super) fn verify(
    pipe: &mut std::os::unix::net::UnixStream,
    pid: u32,
    grant: NativeBackingGrant,
) -> impl Fn() {
    let protocol::Prepared::Ready(ledger) = protocol::receive(pipe).unwrap() else {
        panic!("worker refused")
    };
    ledger.validate_for(grant, PROFILE, regions()).unwrap();
    let snapshot = Snapshot::capture(pid).unwrap();
    snapshot.verify_ledger(PROFILE, &ledger).unwrap();
    for insufficient in [
        NativeBackingGrant {
            maximum_private_bytes: ledger.private_bytes - 1,
            ..grant
        },
        NativeBackingGrant {
            maximum_fixed_mapping_bytes: ledger.image_mapping_bytes + ledger.other_mapping_bytes
                - 1,
            ..grant
        },
    ] {
        assert!(matches!(
            ledger.validate_for(insufficient, PROFILE, regions()),
            Err(NativeBackingRefusal::InsufficientBacking { .. })
        ));
    }
    let mut forged = ledger.clone();
    forged.shared_pool.pool_identity[0] ^= 1;
    assert_eq!(
        snapshot.verify_ledger(PROFILE, &forged),
        Err(NativeBackingRefusal::InvalidLedger)
    );
    pipe.write_all(b"G").unwrap();
    move || {
        Snapshot::capture(pid)
            .unwrap()
            .verify_ledger(PROFILE, &ledger)
            .unwrap()
    }
}
