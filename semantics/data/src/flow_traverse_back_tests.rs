use super::*;
use conduit_core::{kind_id, StructuredInfoValue};
use conduit_kernel::ValueRef;

fn frame(source: Option<&[u8]>, ready: bool) -> (StepIo<1>, StepInputBytes<'_, 1>) {
    (
        StepIo::test_frame(
            [source.map(|bytes| ValueRef {
                slot: 0,
                generation: 1,
                byte_len: bytes.len() as u32,
            })],
            [false],
            [ready.then_some(4)],
            None,
            16,
        ),
        StepInputBytes::test_frame([source], None),
    )
}

#[test]
fn preserves_order_under_pressure_and_retries_then_closes() {
    let kind = kind_id("value/i32");
    let element = StructuredInfoType::leaf(kind.clone()).unwrap();
    let ty = StructuredInfoType::collection(element.clone(), Some(3)).unwrap();
    let contract = CheckedValueContract::new(kind, 4, vec![]).unwrap();
    assert!(matches!(
        FlowTraverseBack::prepare(&ty, contract.clone(), 1024, 2),
        Err(FlowTraversePreparationError::Capacity),
    ));
    let mut back = FlowTraverseBack::prepare(&ty, contract, 1024, 3).unwrap();
    let values = [-5_i32, 0, 11];
    let encoded = StructuredInfoValue::collection(
        ty,
        values
            .iter()
            .map(|value| {
                StructuredInfoValue::leaf(element.clone(), value.to_le_bytes().to_vec()).unwrap()
            })
            .collect(),
    )
    .unwrap()
    .canonical_bytes()
    .unwrap();
    let (mut io, bytes) = frame(Some(&encoded), false);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
    assert!(io.test_consumed(PortId(0)));
    StepBack::<1>::step_committed(&mut back);
    for value in values {
        let (mut io, bytes) = frame(None, false);
        assert_eq!(back.step(&mut io, &bytes), StepOutcome::Await);
        for _ in 0..2 {
            let (mut io, bytes) = frame(None, true);
            assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
            assert_eq!(
                StepBack::<1>::prepared_output(&back, PortId(0)),
                Some(value.to_le_bytes().as_slice())
            );
        }
        StepBack::<1>::step_committed(&mut back);
    }
    let (mut io, bytes) = frame(None, false);
    assert_eq!(back.step(&mut io, &bytes), StepOutcome::Complete);
}

#[test]
fn empty_collection_completes_and_cancel_discards_a_pending_element() {
    let kind = kind_id("value/i32");
    let element = StructuredInfoType::leaf(kind.clone()).unwrap();
    let ty = StructuredInfoType::sequence(element.clone(), 3).unwrap();
    let contract = CheckedValueContract::new(kind, 4, vec![]).unwrap();
    for count in [0, 1] {
        let mut back = FlowTraverseBack::prepare(&ty, contract.clone(), 1024, 3).unwrap();
        let encoded = StructuredInfoValue::sequence(
            ty.clone(),
            (0..count)
                .map(|_| {
                    StructuredInfoValue::leaf(element.clone(), 42_i32.to_le_bytes().to_vec())
                        .unwrap()
                })
                .collect(),
        )
        .unwrap()
        .canonical_bytes()
        .unwrap();
        let (mut io, bytes) = frame(Some(&encoded), false);
        assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
        StepBack::<1>::step_committed(&mut back);
        if count == 1 {
            let (mut io, bytes) = frame(None, true);
            assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
            StepBack::<1>::cancel(&mut back);
        }
        assert!(StepBack::<1>::prepared_output(&back, PortId(0)).is_none());
        let (mut io, bytes) = frame(None, true);
        assert_eq!(back.step(&mut io, &bytes), StepOutcome::Complete);
    }
}
