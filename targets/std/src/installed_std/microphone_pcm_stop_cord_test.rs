use super::*;
use conduit_kernel::{
    scheduler::{
        CordCapacity, CordSpec, FixedScheduler, NodeSpec, RemoteTerminalDisposition,
        SchedulerStatus,
    },
    CordEndpoint, CordId, FixedHostCallBindings, FixedRoutes, FixedSignLog, FixedValueStore,
    HostCallBinding, HostCallOutcome, KernelEvent, NodeId, RemoteEndpointId, RouteRange,
    RouteTarget,
};

#[test]
fn authored_stop_cancels_an_exact_dispatched_capture_and_closes_pcm() {
    let node = NodeId(0);
    let start = RemoteEndpointId(0);
    let stop = RemoteEndpointId(1);
    let pcm = RemoteEndpointId(2);
    let mut routes = FixedRoutes::<1, 1>::new(2);
    routes
        .install(
            node,
            PortId(0),
            RouteRange { start: 0, len: 1 },
            &[RouteTarget {
                cord: CordId(2),
                sink: CordEndpoint::Remote(pcm),
            }],
        )
        .unwrap();
    routes.seal().unwrap();
    let mut calls = FixedHostCallBindings::<1>::new(1);
    calls
        .install(
            node,
            HostCallBinding {
                call: HostCallId(0),
                maximum_input_bytes: 16,
                maximum_output_bytes: MICROPHONE_PCM_BLOCK_BYTES,
            },
        )
        .unwrap();
    calls.seal().unwrap();
    let mut values = FixedValueStore::<8, 64>::new(64).unwrap();
    let continuation = values.store(&[0]).unwrap();
    let finish = Some(values.store(&[1]).unwrap());
    let capacity = |slot_start, byte_capacity| CordCapacity {
        slot_start,
        item_capacity: 1,
        byte_capacity,
        pressure_policy: Default::default(),
    };
    let mut scheduler = FixedScheduler::<_, _, _, 1, 3, 2, 3, 1, 1, 1, 1>::new_with_host_calls(
        [NodeSpec {
            input_cords: [Some(CordId(0)), Some(CordId(1))],
            maximum_step_fuel: 8,
        }],
        [
            CordSpec::remote_ingress(CordId(0), start, (node, PortId(0)), capacity(0, 16)),
            CordSpec::remote_ingress(CordId(1), stop, (node, PortId(1)), capacity(1, 1)),
            CordSpec::remote_egress(
                CordId(2),
                (node, PortId(0)),
                pcm,
                capacity(2, MICROPHONE_PCM_BLOCK_BYTES),
            ),
        ],
        routes,
        calls,
        [MicrophonePcmBack {
            continuation,
            finish,
            stop: StopPhase::Open,
            pending: None,
            complete: false,
        }],
        values,
        FixedSignLog::<64>::new_with_remote_storage(
            (64 * core::mem::size_of::<KernelEvent>()) as u32,
            16,
            conduit_kernel::remote_sign_storage_bytes(16).unwrap(),
        )
        .unwrap(),
    )
    .unwrap();

    scheduler
        .admit_remote_input(start, CordId(0), 0, b"capture")
        .unwrap();
    scheduler.step().unwrap();
    let request = scheduler.next_host_request().unwrap();
    scheduler
        .admit_remote_input(stop, CordId(1), 0, &[])
        .unwrap();
    scheduler.step().unwrap();
    let cancellation = scheduler.next_host_cancellation().unwrap();
    assert_eq!(
        (cancellation.node, cancellation.call, cancellation.request),
        (node, request.call, request.request)
    );
    assert!(!scheduler.remote_egress_terminal(pcm, CordId(2)).unwrap());

    scheduler
        .complete_host_call(
            node,
            request.request,
            HostCallOutcome {
                disposition: HostCallDisposition::Cancelled,
                output: None,
                failure: None,
            },
        )
        .unwrap();
    scheduler.step().unwrap();
    assert_eq!(
        scheduler
            .remote_egress_terminal_disposition(pcm, CordId(2))
            .unwrap(),
        Some(RemoteTerminalDisposition::NormalClose)
    );
    assert!(scheduler.next_host_request().is_none());
    assert_eq!(scheduler.step().unwrap(), SchedulerStatus::Drained);
}
