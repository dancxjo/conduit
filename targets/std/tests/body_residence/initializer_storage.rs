//! Actual constructor requests, with Source/Make/fixture preparation excluded.
//! This observation is supplemental CPU evidence, not allocator confinement or
//! a substitute for the borrowed owner/copy census in the implementation.
use super::{allocation::probe, host, qualification, residence, source};
use std::{cell::Cell, sync::Arc};

#[test]
fn initializer_records_whole_constructor_requests_and_refuses_checked_heap_shortage() {
    let root = qualification::directories();
    let boot = "boot/initializer-storage";
    let selected = Arc::new(residence::selected(
        &root.path().join("snapshots"),
        boot,
        residence::reference(9),
        false,
    ));
    let compiled = source::compile(Some(selected.reference()));
    let interval = Cell::new(None);
    let measured = Cell::new(None);
    let (host, _) = host::initialize_with_options(
        &compiled,
        root.path(),
        boot,
        Some(selected),
        None,
        None,
        || interval.set(Some(probe::ObservationInterval::begin())),
        || measured.set(Some(interval.take().unwrap().finish())),
    )
    .expect("actual checked IMAGE constructor");
    let measured = measured.take().expect("constructor-only interval");
    assert!(measured.allocations > 0);
    assert!(measured.peak_bytes > 0);
    assert_eq!(measured.refused_allocations, 0);
    // Host is still alive here: its registry, advertisement, ledger and concrete
    // residence owner all participated in this same constructor interval.
    assert!(!host.advertisement().capabilities.is_empty());
    println!("whole Std residence constructor: allocations={} reallocations={} requested={} peak={}; excludes Source/Make authoring; includes existing shared IMAGE validation", measured.allocations,
        measured.reallocations, measured.requested_bytes, measured.peak_bytes);
    assert!(residence::images(root.path()).is_empty());
    drop(host);

    // Rebuild a separately checked IMAGE with a small heap. This does not edit
    // a sealed IMAGE or confuse the independent 64MiB resource-pool units with
    // admitted owned preparation storage. No JSON pre-check lease intervenes.
    let read = source::compile(None);
    let entered = Cell::new(false);
    let returned = Cell::new(false);
    let result = host::initialize_with_options(
        &read,
        root.path(),
        "boot/initializer-shortage",
        None,
        None,
        Some(1024),
        || entered.set(true),
        || returned.set(true),
    );
    assert!(
        entered.get(),
        "shortage must reach the actual Std constructor"
    );
    assert!(returned.get());
    let error = result
        .err()
        .expect("insufficient original IMAGE heap refuses");
    assert!(
        error.contains("selected IMAGE managed backing capacity is unavailable"),
        "{error}"
    );
    assert!(residence::images(root.path()).is_empty());
}
