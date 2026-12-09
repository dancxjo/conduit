use super::*;

#[test]
fn confirmed_egress_retirement_reuses_capacity_for_the_next_value() {
    let endpoint = RemoteEndpointId(0);
    let mut values = FixedValueStore::<2, 4>::new(8).unwrap();
    let value = values.store(b"data").unwrap();
    let next_value = values.store(b"next").unwrap();
    let mut routes = FixedRoutes::<2, 1>::new(PORTS as u16);
    routes
        .install(
            NodeId(0),
            PortId(0),
            RouteRange { start: 0, len: 1 },
            &[RouteTarget {
                cord: CordId(0),
                sink: crate::CordEndpoint::Remote(endpoint),
            }],
        )
        .unwrap();
    routes.seal().unwrap();
    let signs = crate::HostedSignLog::new_with_remote_storage(
        8,
        (8 * core::mem::size_of::<crate::KernelEvent>()) as u32,
        3,
        crate::remote_sign_storage_bytes(3).unwrap(),
    )
    .unwrap();
    let mut scheduler = FixedScheduler::<_, _, _, 1, 1, PORTS, 1, 2, 1>::new(
        [node([None; PORTS])],
        [CordSpec::remote_egress(
            CordId(0),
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
            values: [Some(value), Some(next_value), None, None],
            next: 0,
        }],
        values,
        signs,
    )
    .unwrap();

    for sequence in 0..2 {
        scheduler.step().unwrap();
        let offer = scheduler
            .remote_egress_offer(endpoint, CordId(0))
            .unwrap()
            .unwrap();
        assert_eq!(offer.sequence, sequence);
        scheduler
            .remote_egress_accept(endpoint, CordId(0), sequence)
            .unwrap();
        assert_eq!(
            scheduler.retire_confirmed_egress_signs(endpoint, CordId(0), sequence),
            Err(SchedulerError::RemoteDeliveryRejected)
        );
        scheduler
            .remote_egress_delivered(endpoint, CordId(0), sequence)
            .unwrap();
        assert_eq!(
            scheduler.retire_confirmed_egress_signs(endpoint, CordId(0), sequence),
            Ok(3)
        );
        assert_eq!(scheduler.signs().remote_len, 0);
    }
}
