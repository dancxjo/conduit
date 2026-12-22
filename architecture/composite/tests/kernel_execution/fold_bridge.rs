use super::*;

#[test]
fn kernel_fold_commits_one_value_after_pressure_without_advancing_discarded_steps() {
    use conduit_composite::KernelFoldBack;
    use conduit_kernel::ValueRef;

    let definition = fold_definition();
    let planned = planned_fold(&definition);
    let fold = BoundedFoldActivationHost::prepare(&planned, definition, &fold_registry()).unwrap();
    let mut back = KernelFoldBack::prepare(fold, &planned, 128).unwrap();
    let fragment = &planned.selected_plan.fragments[0];
    let parent = conduit_core::bind_active_play(
        &"fold-parent-plan".into(),
        &fragment.host_id,
        &fragment.boot_id,
        1,
    );
    back.bind_parent_play(&parent.active_play_id).unwrap();
    let item = |len| {
        StepIo::test_frame(
            [Some(ValueRef {
                slot: 0,
                generation: 1,
                byte_len: len,
            })],
            [false],
            [None],
            None,
            4,
        )
    };
    let empty = StepInputBytes::test_frame([None], None);
    let closed = |capacity| StepIo::test_frame([None], [true], [capacity], None, 4);

    assert_eq!(
        allocations_during(|| {
            // Discard the first item transaction. The second attempt still has
            // the entire child pool available.
            assert_eq!(
                back.step(
                    &mut item(1),
                    &StepInputBytes::test_frame([Some(b"9")], None)
                ),
                StepOutcome::Progress
            );
            for bytes in [b"1", b"2"] {
                assert_eq!(
                    back.step(
                        &mut item(1),
                        &StepInputBytes::test_frame([Some(bytes)], None)
                    ),
                    StepOutcome::Progress
                );
                StepBack::<1>::step_committed(&mut back);
                assert!((0..128).any(|_| {
                    let mut no_input = StepIo::test_frame([None], [false], [None], None, 4);
                    back.step(&mut no_input, &empty) == StepOutcome::Await
                }));
            }
            let mut excess = item(1);
            assert!(matches!(
                back.step(&mut excess, &StepInputBytes::test_frame([Some(b"3")], None)),
                StepOutcome::Fail(conduit_kernel::Failure {
                    code: conduit_kernel::FailureCode::WorkBudgetExhausted,
                    ..
                })
            ));
            assert!(!excess.test_consumed(KernelPortId(0)));
            assert_eq!(back.step(&mut closed(None), &empty), StepOutcome::Progress);
            StepBack::<1>::step_committed(&mut back);
            assert_eq!(back.step(&mut closed(None), &empty), StepOutcome::Await);
            for _ in 0..2 {
                assert_eq!(
                    back.step(&mut closed(Some(16)), &empty),
                    StepOutcome::Progress
                );
                assert_eq!(
                    StepBack::<1>::prepared_output(&back, KernelPortId(0)),
                    Some(b"2".as_slice())
                );
            }
            StepBack::<1>::step_committed(&mut back);
            assert_eq!(StepBack::<1>::prepared_output(&back, KernelPortId(0)), None);
            assert_eq!(
                back.step(&mut closed(Some(16)), &empty),
                StepOutcome::Complete
            );
        }),
        0
    );
}

#[test]
fn kernel_fold_cancellation_discards_a_staged_final_value() {
    use conduit_composite::KernelFoldBack;

    let definition = fold_definition();
    let planned = planned_fold(&definition);
    let fold = BoundedFoldActivationHost::prepare(&planned, definition, &fold_registry()).unwrap();
    let mut back = KernelFoldBack::prepare(fold, &planned, 128).unwrap();
    let fragment = &planned.selected_plan.fragments[0];
    let parent = conduit_core::bind_active_play(
        &"fold-parent-plan".into(),
        &fragment.host_id,
        &fragment.boot_id,
        1,
    );
    back.bind_parent_play(&parent.active_play_id).unwrap();
    let empty = StepInputBytes::test_frame([None], None);
    let closed = || StepIo::test_frame([None], [true], [Some(16)], None, 4);
    assert_eq!(back.step(&mut closed(), &empty), StepOutcome::Progress);
    StepBack::<1>::step_committed(&mut back);
    assert_eq!(back.step(&mut closed(), &empty), StepOutcome::Progress);
    assert_eq!(
        StepBack::<1>::prepared_output(&back, KernelPortId(0)),
        Some(b"0".as_slice())
    );
    StepBack::<1>::cancel(&mut back);
    StepBack::<1>::step_committed(&mut back);
    assert_eq!(StepBack::<1>::prepared_output(&back, KernelPortId(0)), None);
    assert!(matches!(
        back.step(&mut closed(), &empty),
        StepOutcome::Fail(conduit_kernel::Failure {
            code: conduit_kernel::FailureCode::Cancelled,
            ..
        })
    ));
}
