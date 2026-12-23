//! Typed port transport only. Opaque envelope contents are never admitted as
//! coordinate CPE. The installed producer and independent replay own that proof.
use super::*;
use conduit_kernel::{
    scheduler::{
        CordCapacity, CordSpec, FixedScheduler, NodeSpec, SchedulerStatus, StepBack,
        StepInputBytes, StepIo, StepOutcome,
    },
    CordEndpoint, CordId, FixedRoutes, FixedSignLog, FixedValueStore, KernelEvent, NodeId, PortId,
    RouteRange, RouteTarget, ValueStorage,
};

type Pair = [Vec<u8>; 2];

fn specimen(n: i64, unit: Unit) -> Pair {
    let original = Quantity::new(n, Unit::Meter);
    let result = original.convert(unit).unwrap();
    let ty = quantity_coordinate_evidence_type();
    let StructuredInfoTypeShape::Record { fields, .. } = ty.shape() else {
        panic!()
    };
    let payload = [original.encode().to_vec(), Vec::new()];
    let fields = fields
        .iter()
        .zip(payload)
        .map(|(field, bytes)| {
            StructuredFieldValue::new(
                field.name(),
                StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap(),
            )
            .unwrap()
        })
        .collect();
    let evidence = StructuredInfoValue::record(ty, fields).unwrap();
    [
        evidence.canonical_bytes().unwrap(),
        result.encode().to_vec(),
    ]
}

struct Driver<'a> {
    frames: &'a [Pair; 2],
    sink: Option<usize>,
    delay: u8,
    committed: usize,
    staged: bool,
}
impl StepBack<2> for Driver<'_> {
    fn step(&mut self, io: &mut StepIo<2>, inputs: &StepInputBytes<'_, 2>) -> StepOutcome {
        let Some(frame) = self.frames.get(self.committed) else {
            return StepOutcome::Complete;
        };
        if let Some(index) = self.sink {
            if self.delay != 0 {
                self.delay -= 1;
                io.exhaust_fuel();
                return StepOutcome::Yield;
            }
            let Some(bytes) = inputs.input(PortId(0)) else {
                return StepOutcome::Await;
            };
            assert_eq!(bytes, frame[index]);
            io.consume(PortId(0)).unwrap();
        } else {
            if !frame
                .iter()
                .enumerate()
                .all(|(i, bytes)| io.output_ready_for(PortId(i as u16), bytes.len() as u32))
            {
                return StepOutcome::Await;
            }
            for (i, bytes) in frame.iter().enumerate() {
                io.send_prepared(PortId(i as u16), bytes.len() as u32)
                    .unwrap();
            }
        }
        self.staged = true;
        StepOutcome::Progress
    }
    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        self.frames
            .get(self.committed)?
            .get(usize::from(port.0))
            .map(Vec::as_slice)
    }
    fn step_committed(&mut self) {
        if core::mem::take(&mut self.staged) {
            self.committed += 1;
        }
    }
}

#[test]
fn either_coordinate_port_can_delay_the_next_pair_without_splitting_it() {
    let plot = expanded("cm", "");
    let gear = &plot.gears[0];
    let unit = quantity_coordinate_target(&gear.configuration).unwrap();
    let frames = [specimen(2, unit), specimen(3, unit)];
    assert_eq!(gear.outputs[0].port_id, port_id("evidence"));
    assert_eq!(gear.outputs[1].port_id, port_id("result"));
    for delayed in 0..2 {
        for cancel in [false, true] {
            let mut routes = FixedRoutes::<2, 2>::new(2);
            let cords = core::array::from_fn(|index| {
                let i = index as u16;
                let sink = (NodeId(i + 1), PortId(0));
                routes
                    .install(
                        NodeId(0),
                        PortId(i),
                        RouteRange { start: i, len: 1 },
                        &[RouteTarget {
                            cord: CordId(i),
                            sink: CordEndpoint::local(sink.0, sink.1),
                        }],
                    )
                    .unwrap();
                let bound = gear
                    .checked_front()
                    .value_contract(&FrontValueLocation::Output(
                        gear.outputs[index].port_id.clone(),
                    ))
                    .unwrap()
                    .maximum_bytes;
                let bytes = frames[0][index].len() as u32;
                assert!(bytes <= bound);
                CordSpec::local(
                    CordId(i),
                    (NodeId(0), PortId(i)),
                    sink,
                    CordCapacity {
                        slot_start: i,
                        item_capacity: 1,
                        byte_capacity: bytes,
                        pressure_policy: Default::default(),
                    },
                )
                .with_maximum_value_bytes(bytes)
            });
            routes.seal().unwrap();
            let node = |cord| NodeSpec {
                input_cords: [cord, None],
                maximum_step_fuel: 3,
            };
            let driver = |sink| Driver {
                frames: &frames,
                sink,
                delay: if sink == Some(delayed) { 8 } else { 0 },
                committed: 0,
                staged: false,
            };
            let mut play = FixedScheduler::<_, _, _, 3, 2, 2, 2, 2, 2>::new(
                [node(None), node(Some(CordId(0))), node(Some(CordId(1)))],
                cords,
                routes,
                [driver(None), driver(Some(0)), driver(Some(1))],
                FixedValueStore::<4, 8192>::new(8192).unwrap(),
                FixedSignLog::<64>::new((64 * core::mem::size_of::<KernelEvent>()) as u32).unwrap(),
            )
            .unwrap();
            let mut pressured = false;
            for _ in 0..100 {
                play.step().unwrap();
                if play.drivers()[delayed + 1].committed == 0
                    && play.drivers()[2 - delayed].committed == 1
                {
                    pressured = true;
                    assert_eq!(play.drivers()[0].committed, 1);
                    assert_eq!(play.values().used_items(), 1);
                    assert_eq!(
                        play.cord_usage(CordId((1 - delayed) as u16)).unwrap(),
                        (0, 0)
                    );
                    if cancel {
                        play.cancel().unwrap();
                        assert_eq!(play.step().unwrap(), SchedulerStatus::Cancelled);
                        break;
                    }
                }
                if play.drivers().iter().all(|d| d.committed == 2) {
                    break;
                }
            }
            assert!(pressured);
            if !cancel {
                assert!(play.drivers().iter().all(|d| d.committed == 2));
            }
            assert_eq!(play.values().used_items(), 0);
            assert_eq!(play.values().used_bytes(), 0);
        }
    }
}
