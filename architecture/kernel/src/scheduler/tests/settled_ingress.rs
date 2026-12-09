//! Exercise a settlement boundary with real bounded queue admission.
use super::*;
use crate::{remote_sign_storage_bytes, HostedSignLog};
use core::mem::size_of;

struct Drain(u32);

impl StepBack<PORTS> for Drain {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if io.host_completion().is_some() {
            io.consume_host_completion().unwrap();
            StepOutcome::Progress
        } else if let Some(input) = io.input(PortId(0)) {
            io.request_host_call(
                RequestId(self.0),
                HostCallId(0),
                BoundedValueRef::new(input, 4).unwrap(),
            )
            .unwrap();
            self.0 += 1;
            io.consume(PortId(0)).unwrap();
            StepOutcome::Progress
        } else if io.input_closed(PortId(0)) {
            StepOutcome::Complete
        } else {
            StepOutcome::Await
        }
    }
}

#[test]
fn scheduler_settlement_keeps_pending_pcm_and_reuses_the_same_sign_slots() {
    let endpoint = RemoteEndpointId(0);
    let cord = CordId(0);
    let mut routes = FixedRoutes::<2, 1>::new(PORTS as u16);
    routes.seal().unwrap();
    let signs = HostedSignLog::new_with_remote_storage(
        16,
        16 * size_of::<crate::KernelEvent>() as u32,
        2,
        remote_sign_storage_bytes(2).unwrap(),
    )
    .unwrap();
    let mut bindings = FixedHostCallBindings::<1>::new(1);
    bindings
        .install(
            NodeId(0),
            HostCallBinding {
                call: HostCallId(0),
                maximum_input_bytes: 4,
                maximum_output_bytes: 0,
            },
        )
        .unwrap();
    bindings.seal().unwrap();
    let mut scheduler = FixedScheduler::<_, _, _, 1, 1, PORTS, 1, 2, 1, 1, 1>::new_with_host_calls(
        [node([Some(cord), None])],
        [CordSpec::remote_ingress(
            cord,
            endpoint,
            (NodeId(0), PortId(0)),
            CordCapacity {
                slot_start: 0,
                item_capacity: 1,
                byte_capacity: 4,
                pressure_policy: Default::default(),
            },
        )],
        routes,
        bindings,
        [Drain(1)],
        FixedValueStore::<1, 4>::new(4).unwrap(),
        signs,
    )
    .unwrap();
    let capacity = scheduler.signs().allocation_capacity();
    assert_eq!(
        scheduler.retire_settled_local_ingress(RemoteEndpointId(1), cord),
        Err(SchedulerError::InvalidRemoteCordAccess),
    );
    for sequence in 0..100 {
        assert_eq!(
            scheduler
                .admit_remote_input(endpoint, cord, sequence, b"pcm!")
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence },
        );
        assert_eq!(
            scheduler
                .retire_settled_local_ingress(endpoint, cord)
                .unwrap(),
            0
        );
        assert_eq!(
            scheduler.retire_confirmed_remote_delivery(
                endpoint,
                cord,
                crate::RemoteCordDirection::Ingress,
                sequence,
            ),
            Err(SchedulerError::RemoteDeliveryRejected),
        );
        assert_eq!(
            scheduler
                .admit_remote_input(endpoint, cord, sequence + 1, b"pcm!")
                .unwrap(),
            RemoteIngressOutcome::Full {
                sequence: sequence + 1
            },
        );
        assert!(matches!(
            scheduler.step().unwrap(),
            SchedulerStatus::Progress { .. }
        ));
        assert_eq!(scheduler.cord_usage(cord).unwrap(), (0, 0));
        let request = scheduler.next_host_request().unwrap();
        assert_eq!(scheduler.host_value(request.input.value).unwrap(), b"pcm!");
        assert_eq!(
            scheduler
                .retire_settled_local_ingress(endpoint, cord)
                .unwrap(),
            0
        );
        scheduler
            .complete_host_call(
                request.node,
                request.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: None,
                    failure: None,
                },
            )
            .unwrap();
        assert_eq!(
            scheduler
                .retire_settled_local_ingress(endpoint, cord)
                .unwrap(),
            0
        );
        assert!(matches!(
            scheduler.step().unwrap(),
            SchedulerStatus::Progress { .. }
        ));
        assert_eq!(
            scheduler
                .ordered_ingress_consumed_before(endpoint, cord)
                .unwrap(),
            sequence + 1,
        );
        let retired = if sequence % 2 == 0 {
            scheduler.retire_settled_local_ingress(endpoint, cord)
        } else {
            scheduler.retire_confirmed_remote_delivery(
                endpoint,
                cord,
                crate::RemoteCordDirection::Ingress,
                sequence,
            )
        };
        assert_eq!(retired.unwrap(), 1);
    }
    scheduler.close_remote_input(endpoint, cord).unwrap();
    assert_eq!(
        scheduler
            .retire_settled_local_ingress(endpoint, cord)
            .unwrap(),
        0
    );
    assert!(scheduler
        .signs()
        .contains_kind(KernelEventKind::RemoteInputClosed));
    assert!(scheduler.signs().retention_gap().unwrap().entries >= 100);
    assert_eq!(scheduler.signs().allocation_capacity(), capacity);
}
