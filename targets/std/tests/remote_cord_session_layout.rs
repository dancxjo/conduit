//! Exact requested memory for endpoint session preparation.
use conduit_plan_lowering::lowering::lower_plan_fragment;
use conduit_std_host::remote_cord_sessions::RemoteCordSessions;

#[allow(dead_code)]
#[path = "../../../architecture/body/tests/common/admission_allocation_probe.rs"]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;

#[test]
fn current_fragment_session_layout_covers_retained_and_peak_backing() {
    let exact = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
    for fragment in &exact.plan.fragments {
        let lowered = lower_plan_fragment(fragment).unwrap();
        let (layout, probe) =
            allocation_probe::observe(|| RemoteCordSessions::owned_layout(fragment, &lowered));
        assert_eq!((probe.allocations, probe.reallocations), (0, 0));
        let layout = layout.unwrap();
        let (sessions, probe) =
            allocation_probe::observe(|| RemoteCordSessions::prepare(fragment, &lowered));
        let sessions = sessions.unwrap();
        assert_eq!(layout.endpoints, sessions.len());
        assert_eq!(probe.retained_bytes(), layout.retained_owned_bytes);
        assert_eq!(probe.peak_bytes, layout.retained_owned_bytes);
        assert_eq!(probe.reallocations, 0);

        let mut foreign = lowered.clone();
        foreign.remote_endpoints[0].line.line_id = "line/foreign".into();
        let (result, probe) =
            allocation_probe::observe(|| RemoteCordSessions::owned_layout(fragment, &foreign));
        assert_eq!(
            result,
            Err("lowered remote endpoint Line is outside the sealed Cord")
        );
        assert_eq!((probe.allocations, probe.reallocations), (0, 0));

        let mut duplicate = lowered;
        duplicate
            .remote_endpoints
            .push(duplicate.remote_endpoints[0].clone());
        let (result, probe) =
            allocation_probe::observe(|| RemoteCordSessions::owned_layout(fragment, &duplicate));
        assert_eq!(
            result,
            Err("std fragment repeats a remote endpoint identity")
        );
        assert_eq!((probe.allocations, probe.reallocations), (0, 0));
    }
}
