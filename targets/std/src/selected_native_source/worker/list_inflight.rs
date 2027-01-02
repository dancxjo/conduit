//! Linux unit tests only. Hold the real provider's successful read while the
//! slot still owns the request, before the worker accepts or publishes bytes.
use super::{NativeReadContext, NativeWorker};
use crate::{scoped_namespace::documents::*, selected_native_source::NativeProvider, *};
use conduit_core::*;
use conduit_planner::*;
use conduit_plot::*;
use std::{
    fs::File,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
};

#[path = "../../../tests/document_list/fixture.rs"]
mod fixture;
use fixture::{checked, limits, plan, retire, text, Capture};

#[derive(Default)]
pub(super) struct Gate {
    operator: Option<RunControl>,
    ready: OnceLock<(u64, usize)>,
    interrupted: AtomicBool,
    observed_cancel: AtomicBool,
}

impl Gate {
    pub(super) fn hold(&self, context: &NativeReadContext<'_>, generation: u64, bytes: usize) {
        self.ready.set((generation, bytes)).unwrap();
        // The existing capture deadline bounds a failed test. Elapsed time
        // never triggers a successful interruption.
        while !context.should_stop() {
            std::thread::yield_now();
        }
        self.observed_cancel
            .store(context.cancelled(), Ordering::Release);
    }

    pub(super) fn interrupt(&self, worker: &NativeWorker, generation: u64) {
        let Some(&(running, _)) = self.ready.get() else {
            return;
        };
        if self.interrupted.swap(true, Ordering::AcqRel) {
            return;
        }
        assert_eq!(generation, running);
        let in_flight = {
            let state = worker.control.state.lock().unwrap();
            state.running && !state.stopping && state.provider.is_none() && state.reply.is_none()
        };
        assert!(in_flight && !worker.control.cancelled.load(Ordering::Acquire));
        if let Some(operator) = &self.operator {
            operator
                .request_stop(RunControlRequestId::new("stop-list").unwrap())
                .unwrap();
        } else {
            // The same private shutdown signal used by retirement. The public
            // Host stays exclusively borrowed until the Play settles.
            worker.stop();
        }
    }
}

#[test]
fn operator_cancels_dispatched_list_before_commit() {
    exercise(true);
}

#[test]
fn worker_shutdown_with_a_pending_list_refuses_publication() {
    exercise(false);
}

fn exercise(operator: bool) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("member")).unwrap();
    let install = |host: &mut StdHost| {
        install_list(host, File::open(folder.path()).unwrap(), limits()).unwrap()
    };
    let mut host = StdHost::new();
    let listing = install(&mut host);
    let plot = checked();
    let select = |host: &StdHost, list: &InstalledListing| {
        plan(
            host,
            &plot,
            std::slice::from_ref(host.native_source_planning_grant().unwrap()),
            list.request.len() as u32,
            list.result_bytes,
        )
        .unwrap()
    };
    let selected = select(&host, &listing);
    let grant = host.native_source_planning_grant().unwrap().clone();
    let generation = host.advertisement().offer_generation;
    let reserved = host
        .native_source_worker_inspection()
        .unwrap()
        .reserved_bytes;
    let control = RunControl::default();
    let NativeProvider::Worker(worker) = &host.native_source.as_ref().unwrap().provider else {
        panic!("List must use the installed worker")
    };
    let slot = worker.control.clone();
    assert!(slot
        .list_gate
        .set(Gate {
            operator: operator.then(|| control.clone()),
            ..Default::default()
        })
        .is_ok());
    let mut sink = Capture::default();
    let outcome = listing.run_checked(&mut host, &selected, &mut sink, &control);
    let gate = slot.list_gate.get().unwrap();
    let &(request, bytes) = gate.ready.get().unwrap();
    assert_eq!(bytes, listing.result_bytes as usize);
    assert!(gate.interrupted.load(Ordering::Acquire));
    assert!(gate.observed_cancel.load(Ordering::Acquire));
    assert!(sink.committed.is_none());
    let settled = {
        let state = slot.state.lock().unwrap();
        !state.running
            && state.provider.is_some()
            && state.reply.is_none()
            && state.stopping != operator
    };
    assert!(settled);
    let held = host.native_source_worker_inspection().unwrap();
    assert!(held.idle_backing_is_reserved);
    assert_eq!(held.reserved_bytes, reserved);
    assert_eq!(host.native_source_planning_grant(), Some(&grant));
    println!("operator={operator} host={} boot={} plan={} generation={generation:?} request={request} buffered={bytes} reserved={reserved} commits=0", grant.host_id.as_str(), grant.boot_id.as_str(), selected.plan_id.as_str());
    if operator {
        let report = outcome.unwrap();
        let kernel = report.kernel.unwrap();
        let [receipt] = report.control_receipts.as_slice() else {
            panic!("one stop receipt")
        };
        assert_eq!(receipt.request_id.as_str(), "stop-list");
        assert_eq!(receipt.disposition, RunControlDisposition::Accepted);
        assert_eq!(receipt.active_play_id, kernel.active_play.active_play_id);
        assert_eq!(kernel.active_play.plan_id, selected.plan_id);
        assert!(kernel
            .kernel_sign
            .iter()
            .any(|event| event.kind == conduit_kernel::KernelEventKind::HostCallRequested));
        assert!(report
            .observations
            .iter()
            .any(
                |obs| obs.active_play_id.as_ref() == Some(&receipt.active_play_id)
                    && matches!(
                        obs.kind,
                        ObservationKind::PlanTerminal {
                            disposition: TerminalDisposition::Cancelled {
                                reason: CancellationReason::OperatorRequested
                            }
                        }
                    )
            ));
        println!("accepted stop for Play {}", receipt.active_play_id.as_str());
    } else {
        let Err(ListError::Runtime(reason)) = outcome else {
            panic!("shutdown must refuse")
        };
        println!("shutdown: {reason}");
        assert!(reason.contains("native worker read: Cancelled"), "{reason}");
        let Err(ListError::Runtime(lost)) =
            listing.run_checked(&mut host, &selected, &mut sink, &RunControl::default())
        else {
            panic!("stopped worker accepted another List")
        };
        println!("before retirement: {lost}");
        assert_eq!(
            lost,
            "native worker is not ready and quiescent for a child Play"
        );
        assert!(sink.committed.is_none());
    }
    retire(&mut host);
    assert!(slot.exited.load(Ordering::Acquire));
    assert!(slot.state.lock().unwrap().provider.is_none());
    drop(slot);
    let fresh = install(&mut host);
    assert!(host.advertisement().offer_generation.0 > generation.0);
    assert_ne!(fresh.request, listing.request);
    assert_ne!(
        host.native_source_planning_grant().unwrap().grant_id,
        grant.grant_id
    );
    assert!(matches!(
        listing.run_checked(&mut host, &selected, &mut sink, &RunControl::default()),
        Err(ListError::Unavailable)
    ));
    assert!(sink.committed.is_none());
    let new_plan = select(&host, &fresh);
    fresh
        .run_checked(&mut host, &new_plan, &mut sink, &RunControl::default())
        .unwrap();
    let (play, delivered) = sink.committed.unwrap();
    assert_eq!(play.plan_id, new_plan.plan_id);
    assert_eq!(delivered.bytes.len(), fresh.result_bytes as usize);
    let result = StructuredInfoValue::from_canonical_bytes(&delivered.bytes).unwrap();
    let request = StructuredInfoValue::from_canonical_bytes(&fresh.request).unwrap();
    for key in ["scope", "revision"] {
        assert_eq!(text(&result, key), text(&request, key));
    }
    println!(
        "fresh generation={:?} committed Play {}",
        host.advertisement().offer_generation,
        play.active_play_id.as_str()
    );
    retire(&mut host);
}
