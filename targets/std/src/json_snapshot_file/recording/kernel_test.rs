//! Production scheduler with numeric fixture routes and the selected file effect.
use super::JsonSnapshotFileRefusal;
use conduit_dht11_observation::recording_publication::{
    RecordingCommitObserver, RecordingSnapshotBack,
};
use conduit_kernel::{self as k, scheduler::*, ValueStorage};
use std::{cell::Cell, rc::Rc};

enum Back {
    Source { value: k::ValueRef, sent: bool },
    Publish(Box<RecordingSnapshotBack>),
    Sink(Rc<Cell<u32>>),
}
impl StepBack<1> for Back {
    fn step(&mut self, io: &mut StepIo<1>, bytes: &StepInputBytes<'_, 1>) -> StepOutcome {
        match self {
            Self::Publish(back) => back.step(io, bytes),
            Self::Source { value, sent } => {
                if *sent {
                    return StepOutcome::Complete;
                }
                if !io.output_ready(k::PortId(0)) {
                    return StepOutcome::Await;
                }
                io.send(k::PortId(0), *value).unwrap();
                *sent = true;
                StepOutcome::Progress
            }
            Self::Sink(count) => {
                if io.input(k::PortId(0)).is_some() {
                    io.consume(k::PortId(0)).unwrap();
                    count.set(count.get() + 1);
                    StepOutcome::Progress
                } else if io.input_closed(k::PortId(0)) {
                    io.consume_closed(k::PortId(0)).unwrap();
                    StepOutcome::Complete
                } else {
                    StepOutcome::Await
                }
            }
        }
    }
    fn step_committed(&mut self) {
        if let Self::Publish(back) = self {
            <RecordingSnapshotBack as StepBack<1>>::step_committed(back);
        }
    }
    fn cancel(&mut self) {
        if let Self::Publish(back) = self {
            <RecordingSnapshotBack as StepBack<1>>::cancel(back);
        }
    }
}

/// The effect receives the exact bytes held by the scheduler. The test does not
/// call `step_committed`; only the scheduler can advance the observer.
pub(super) fn publish(
    back: RecordingSnapshotBack,
    observer: &RecordingCommitObserver,
    content: &[u8],
    reference: &[u8],
    reject: bool,
    mut effect: impl FnMut(
        k::scheduler::HostCallRequest,
        &[u8],
    ) -> Result<Vec<u8>, JsonSnapshotFileRefusal>,
) {
    let mut values = k::FixedValueStore::<4, 4096>::new(4 * 4096).unwrap();
    let input = values.store(content).unwrap();
    let nodes = [
        NodeSpec {
            input_cords: [None],
            maximum_step_fuel: 16,
        },
        NodeSpec {
            input_cords: [Some(k::CordId(0))],
            maximum_step_fuel: 16,
        },
        NodeSpec {
            input_cords: [Some(k::CordId(1))],
            maximum_step_fuel: 16,
        },
    ];
    let cords = core::array::from_fn(|i| {
        CordSpec::local(
            k::CordId(i as u16),
            (k::NodeId(i as u16), k::PortId(0)),
            (k::NodeId(i as u16 + 1), k::PortId(0)),
            CordCapacity {
                slot_start: i as u16,
                item_capacity: 1,
                byte_capacity: 4096,
                pressure_policy: Default::default(),
            },
        )
    });
    let mut routes = k::FixedRoutes::<3, 2>::new(1);
    for i in 0..2 {
        routes
            .install(
                k::NodeId(i),
                k::PortId(0),
                k::RouteRange { start: i, len: 1 },
                &[k::RouteTarget {
                    cord: k::CordId(i),
                    sink: k::CordEndpoint::local(k::NodeId(i + 1), k::PortId(0)),
                }],
            )
            .unwrap();
    }
    routes.seal().unwrap();
    let mut calls = k::FixedHostCallBindings::<3>::new(1);
    calls
        .install(
            k::NodeId(1),
            k::HostCallBinding {
                call: k::HostCallId(0),
                maximum_input_bytes: 4096,
                maximum_output_bytes: 512,
            },
        )
        .unwrap();
    calls.seal().unwrap();
    let seen = Rc::new(Cell::new(0));
    let mut kernel = FixedScheduler::<_, _, _, 3, 2, 1, 2, 3, 2, 3, 3>::new_with_host_calls(
        nodes,
        cords,
        routes,
        calls,
        [
            Back::Source {
                value: input,
                sent: false,
            },
            Back::Publish(Box::new(back)),
            Back::Sink(seen.clone()),
        ],
        values,
        k::FixedSignLog::<128>::new((128 * core::mem::size_of::<k::KernelEvent>()) as u32).unwrap(),
    )
    .unwrap();
    let mut requests = 0;
    let mut terminal = false;
    for _ in 0..40 {
        if let Some(request) = kernel.next_host_request() {
            requests += 1;
            assert_eq!(requests, 1);
            assert_eq!(observer.committed(), None);
            let bytes = kernel.host_value(request.input.value).unwrap();
            assert_eq!(bytes, content);
            let returned = effect(request, bytes).unwrap();
            assert_eq!(returned, reference);
            assert_eq!(observer.committed(), None);
            let output =
                k::BoundedValueRef::new(kernel.store_host_value(&returned).unwrap(), 512).unwrap();
            kernel
                .complete_host_call(
                    request.node,
                    request.request,
                    k::HostCallOutcome {
                        disposition: k::HostCallDisposition::Completed,
                        output: Some(output),
                        failure: None,
                    },
                )
                .unwrap();
            assert_eq!(observer.committed(), None);
        }
        match kernel.step() {
            Ok(SchedulerStatus::Drained) => {
                terminal = true;
                break;
            }
            Err(SchedulerError::BackFailed(failure)) if reject => {
                assert_eq!(failure.code, k::FailureCode::InvalidInput);
                terminal = true;
                break;
            }
            Err(error) => panic!("kernel refused selected recording: {error:?}"),
            _ => {}
        }
    }
    assert!(terminal);
    assert_eq!(requests, u32::from(!reject));
    assert_eq!(seen.get(), u32::from(!reject));
    assert_eq!(observer.committed_content_matches(content), !reject);
}
