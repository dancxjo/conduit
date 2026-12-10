//! Commit each reservation and its observable disposition in one kernel Step.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{port_id, ConfigurationValue, FrontValueLocation, PlannedGear};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    CanonicalValue, PortId,
};
use conduit_semantic_catalog::FLOW_ADMISSION_LIMIT_KEY;

const OFFERED: PortId = PortId(0);
const ADMITTED: PortId = PortId(0);
const REFUSED: PortId = PortId(1);
const EXHAUSTED: PortId = PortId(2);

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::FLOW_ADMISSION_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct FlowAdmissionBack {
    remaining: u16,
    signal: CanonicalValue,
}

impl<const PORTS: usize> StepBack<PORTS> for FlowAdmissionBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let Some(value) = io.input(OFFERED) else {
            if io.input_closed(OFFERED) {
                io.consume_closed(OFFERED).expect("closed admission input");
                return StepOutcome::Complete;
            }
            return StepOutcome::Await;
        };

        if self.remaining == 0 {
            if !io.output_ready_for(REFUSED, 0) {
                return StepOutcome::Await;
            }
            io.consume(OFFERED).expect("present refused value");
            io.send_canonical(REFUSED, self.signal.clone())
                .expect("ready refusal output");
            return StepOutcome::Progress;
        }

        let final_admission = self.remaining == 1;
        if !io.output_ready_for(ADMITTED, value.byte_len)
            || (final_admission && !io.output_ready_for(EXHAUSTED, 0))
        {
            return StepOutcome::Await;
        }
        io.consume(OFFERED).expect("present admitted value");
        io.send(ADMITTED, value).expect("ready admission output");
        if final_admission {
            io.send_canonical(EXHAUSTED, self.signal.clone())
                .expect("ready exhaustion output");
        }
        self.remaining -= 1;
        StepOutcome::Progress
    }
}

fn validate(gear: &PlannedGear) -> Result<(u32, u16), String> {
    let item = gear
        .semantic_contract
        .value_contracts()
        .iter()
        .find(|entry| entry.location == FrontValueLocation::Input(port_id("offered")))
        .ok_or("finite admission requires its exact input envelope")?;
    let offer = conduit_std_offers::flow_admission_offer(&item.contract)?;
    let [limit] = gear.configuration.as_slice() else {
        return Err("finite admission requires one authored limit".into());
    };
    let ConfigurationValue::U64(maximum) = limit.value else {
        return Err("finite admission limit is not U64".into());
    };
    let maximum = u16::try_from(maximum)
        .ok()
        .filter(|maximum| *maximum != 0)
        .ok_or("finite admission limit is outside its supported range")?;
    if limit.key != FLOW_ADMISSION_LIMIT_KEY
        || gear.kind_id != offer.kind_id
        || gear.kind_contract_revision != offer.kind_contract_revision
        || gear.capability_id != offer.capability_id
        || gear.execution_profile_id != offer.implementation.execution_profile_id
        || gear.implementation_id != offer.implementation.implementation_id
        || gear.artifact_id != offer.implementation.artifact_id
        || gear.inputs != offer.inputs
        || gear.outputs != offer.outputs
        || gear.semantic_contract != offer.semantic_contract
        || gear.limits != offer.limits
        || !gear.host_calls.is_empty()
        || gear.base.is_some()
        || !gear.resources.is_empty()
        || !gear.authority.is_empty()
        || !gear.pool_references.is_empty()
        || !gear.realization_properties.is_empty()
        || !gear.realization_characteristics.is_empty()
    {
        return Err("finite admission differs from its selected realization".into());
    }
    Ok((item.contract.maximum_bytes, maximum))
}

fn budget(gear: &PlannedGear) -> Result<BackBudget, String> {
    Ok(BackBudget {
        value_items: 1,
        value_bytes: 0,
        maximum_value_bytes: validate(gear)?.0,
        host_requests: 0,
        sign_items: 32,
    })
}

fn prepare(
    gear: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let (_, remaining) = validate(gear)?;
    Ok(InstalledBack::FlowAdmission(FlowAdmissionBack {
        remaining,
        signal: CanonicalValue::new(&[]).expect("canonical Empty"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::ValueRef;

    #[test]
    fn blocked_exhaustion_does_not_spend_the_last_reservation() {
        let value = ValueRef {
            slot: 1,
            generation: 1,
            byte_len: 5,
        };
        let mut back = FlowAdmissionBack {
            remaining: 2,
            signal: CanonicalValue::new(&[]).unwrap(),
        };
        let input = StepInputBytes::test_frame([None; 3], None);
        let frame =
            |capacity| StepIo::test_frame([Some(value), None, None], [false; 3], capacity, None, 4);

        let mut first = frame([Some(5), None, None]);
        assert_eq!(back.step(&mut first, &input), StepOutcome::Progress);
        assert_eq!(first.test_output(ADMITTED), Some(value));
        assert!(first.test_canonical_output().is_none());

        let mut blocked = frame([Some(5), None, None]);
        assert_eq!(back.step(&mut blocked, &input), StepOutcome::Await);
        assert!(!blocked.test_consumed(OFFERED));
        assert_eq!(back.remaining, 1);

        let mut final_slot = frame([Some(5), None, Some(1)]);
        assert_eq!(back.step(&mut final_slot, &input), StepOutcome::Progress);
        assert_eq!(final_slot.test_output(ADMITTED), Some(value));
        assert_eq!(
            final_slot.test_canonical_output().map(|(port, _)| *port),
            Some(EXHAUSTED)
        );

        let mut refused = frame([None, Some(1), None]);
        assert_eq!(back.step(&mut refused, &input), StepOutcome::Progress);
        assert!(refused.test_consumed(OFFERED));
        assert_eq!(
            refused.test_canonical_output().map(|(port, _)| *port),
            Some(REFUSED)
        );
    }

    #[test]
    fn delivers_two_admissions_one_exhaustion_and_one_refusal_on_exact_cords() {
        use conduit_kernel::{
            scheduler::{CordCapacity, CordSpec, FixedScheduler, NodeSpec, SchedulerStatus},
            CordEndpoint, CordId, FixedRoutes, FixedSignLog, FixedValueStore, KernelEvent, NodeId,
            RemoteEndpointId, RouteRange, RouteTarget,
        };

        let node = NodeId(0);
        let ingress = RemoteEndpointId(0);
        let mut routes = FixedRoutes::<3, 3>::new(3);
        for port in 0..3 {
            let cord = CordId(port + 1);
            let peer = RemoteEndpointId(port + 1);
            routes
                .install(
                    node,
                    PortId(port),
                    RouteRange {
                        start: port,
                        len: 1,
                    },
                    &[RouteTarget {
                        cord,
                        sink: CordEndpoint::Remote(peer),
                    }],
                )
                .unwrap();
        }
        routes.seal().unwrap();
        let capacity = |slot_start| CordCapacity {
            slot_start,
            item_capacity: 1,
            byte_capacity: 1,
            pressure_policy: Default::default(),
        };
        let mut scheduler = FixedScheduler::<_, _, _, 1, 4, 3, 4, 3, 3>::new(
            [NodeSpec {
                input_cords: [Some(CordId(0)), None, None],
                maximum_step_fuel: 8,
            }],
            [
                CordSpec::remote_ingress(CordId(0), ingress, (node, OFFERED), capacity(0)),
                CordSpec::remote_egress(
                    CordId(1),
                    (node, ADMITTED),
                    RemoteEndpointId(1),
                    capacity(1),
                ),
                CordSpec::remote_egress(
                    CordId(2),
                    (node, REFUSED),
                    RemoteEndpointId(2),
                    capacity(2),
                ),
                CordSpec::remote_egress(
                    CordId(3),
                    (node, EXHAUSTED),
                    RemoteEndpointId(3),
                    capacity(3),
                ),
            ],
            routes,
            [FlowAdmissionBack {
                remaining: 2,
                signal: CanonicalValue::new(&[]).unwrap(),
            }],
            FixedValueStore::<8, 8>::new(8).unwrap(),
            FixedSignLog::<64>::new_with_remote_storage(
                (64 * core::mem::size_of::<KernelEvent>()) as u32,
                32,
                conduit_kernel::remote_sign_storage_bytes(32).unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        let deliver =
            |scheduler: &mut FixedScheduler<_, _, _, 1, 4, 3, 4, 3, 3>, cord, expected: &[u8]| {
                let endpoint = RemoteEndpointId(cord);
                let id = CordId(cord);
                let offer = scheduler
                    .remote_egress_offer(endpoint, id)
                    .unwrap()
                    .unwrap();
                assert_eq!(scheduler.host_value(offer.value).unwrap(), expected);
                scheduler
                    .remote_egress_accept(endpoint, id, offer.sequence)
                    .unwrap();
                scheduler
                    .remote_egress_delivered(endpoint, id, offer.sequence)
                    .unwrap();
            };

        scheduler
            .admit_remote_input(ingress, CordId(0), 0, &[b'a'])
            .unwrap();
        scheduler.step().unwrap();
        scheduler
            .admit_remote_input(ingress, CordId(0), 1, &[b'b'])
            .unwrap();
        scheduler.step().unwrap();
        assert_eq!(scheduler.step().unwrap(), SchedulerStatus::Idle);
        assert!(scheduler
            .remote_egress_offer(RemoteEndpointId(3), CordId(3))
            .unwrap()
            .is_none());
        deliver(&mut scheduler, 1, b"a");

        scheduler.step().unwrap();
        deliver(&mut scheduler, 1, b"b");
        deliver(&mut scheduler, 3, b"");
        scheduler
            .admit_remote_input(ingress, CordId(0), 2, &[b'c'])
            .unwrap();
        scheduler.step().unwrap();
        deliver(&mut scheduler, 2, b"");
        assert!(scheduler
            .remote_egress_offer(RemoteEndpointId(1), CordId(1))
            .unwrap()
            .is_none());
        assert!(scheduler
            .remote_egress_offer(RemoteEndpointId(3), CordId(3))
            .unwrap()
            .is_none());
        scheduler.close_remote_input(ingress, CordId(0)).unwrap();
        scheduler.step().unwrap();
        for endpoint in 1..=3 {
            assert!(scheduler
                .remote_egress_terminal(RemoteEndpointId(endpoint), CordId(endpoint))
                .unwrap());
        }
        assert_eq!(scheduler.step().unwrap(), SchedulerStatus::Drained);
    }
}
