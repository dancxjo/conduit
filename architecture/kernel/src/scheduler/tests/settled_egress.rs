//! A protected egress can reuse bounded evidence after exact peer delivery.
use super::*;
use crate::{remote_sign_storage_bytes, HostedSignLog, RemoteCordDirection};
use core::mem::size_of;

#[test]
fn confirmed_egress_reuses_one_transfer_of_sign_slots() {
    let endpoint = RemoteEndpointId(0);
    let cord = CordId(0);
    let mut values = FixedValueStore::<4, 4>::new(16).unwrap();
    let offered_values = core::array::from_fn(|_| Some(values.store(b"data").unwrap()));
    let mut routes = FixedRoutes::<2, 1>::new(PORTS as u16);
    routes
        .install(
            NodeId(0),
            PortId(0),
            RouteRange { start: 0, len: 1 },
            &[RouteTarget {
                cord,
                sink: crate::CordEndpoint::Remote(endpoint),
            }],
        )
        .unwrap();
    routes.seal().unwrap();
    let signs = HostedSignLog::new_with_remote_storage(
        16,
        16 * size_of::<crate::KernelEvent>() as u32,
        4,
        remote_sign_storage_bytes(4).unwrap(),
    )
    .unwrap();
    let mut scheduler = FixedScheduler::<_, _, _, 1, 1, PORTS, 1, 2, 1>::new(
        [node([None; PORTS])],
        [CordSpec::remote_egress(
            cord,
            (NodeId(0), PortId(0)),
            endpoint,
            CordCapacity {
                slot_start: 0,
                item_capacity: 1,
                byte_capacity: 4,
                pressure_policy: Default::default(),
            },
        )],
        routes,
        [Driver::Source {
            values: offered_values,
            next: 0,
        }],
        values,
        signs,
    )
    .unwrap();

    for sequence in 0..4 {
        scheduler.step().unwrap();
        let offer = scheduler
            .remote_egress_offer(endpoint, cord)
            .unwrap()
            .unwrap();
        assert_eq!(offer.sequence, sequence);
        scheduler
            .remote_egress_accept(endpoint, cord, sequence)
            .unwrap();
        assert_eq!(
            scheduler.retire_confirmed_remote_delivery(
                endpoint,
                cord,
                RemoteCordDirection::Egress,
                sequence
            ),
            Err(SchedulerError::RemoteDeliveryRejected),
        );
        scheduler
            .remote_egress_delivered(endpoint, cord, sequence)
            .unwrap();
        assert_eq!(
            scheduler.retire_confirmed_remote_delivery(
                endpoint,
                cord,
                RemoteCordDirection::Egress,
                sequence
            ),
            Ok(3),
        );
    }
    scheduler.step().unwrap();
    assert!(scheduler.remote_egress_terminal(endpoint, cord).unwrap());
    assert!(scheduler.signs().retention_gap().unwrap().entries >= 12);
}
