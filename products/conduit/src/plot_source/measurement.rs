//! Test-only markers on the ordinary owner thread. Run each cold case
//! alone in a fresh process. An absent initializer is reuse, not zero work.
use std::{cell::RefCell, time::Instant};
struct Trace {
    last: Instant,
    stages: Vec<(&'static str, u128)>,
}
thread_local! {static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) }; }
pub(crate) fn runtime(
    run: &conduit_std_host::NumericValueRun,
    plot: &conduit_plot::ExpandedCanonicalPlot,
) {
    if TRACE.with_borrow(Option::is_some) {
        eprintln!("spectra_runtime source={} timing={:?} rounds={} pressure={} control_bytes={} controller_bytes={}",plot.source_document_id.as_str(),run.report.timing,run.report.rounds,run.report.pressured_transfers,run.report.control_bytes,run.report.controller_bytes);
    }
}
pub(crate) fn mark(label: &'static str) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(t) = trace {
            let now = Instant::now();
            t.stages.push((label, (now - t.last).as_nanos()));
            t.last = now;
        }
    });
}
pub(crate) fn measure<T>(label: &str, body: impl FnOnce() -> T) -> T {
    let stages = Vec::with_capacity(20);
    let start = Instant::now();
    TRACE.set(Some(Trace {
        last: start,
        stages,
    }));
    let value = body();
    let elapsed = start.elapsed();
    let trace = TRACE.take().unwrap();
    eprint!("spectra_profile {label} elapsed_ns={}", elapsed.as_nanos());
    for (stage, ns) in trace.stages {
        eprint!(" {stage}_ns={ns}");
    }
    eprintln!();
    value
}
