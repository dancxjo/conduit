use super::*;

#[test]
fn foreign_duplicate_and_oversized_terminal_evidence_refuse_before_execution() {
    let mut case = case();
    let old = old_run(&mut case);
    let mut gate = ReluctantReplanGate::default();
    let mut output = Outputs::default();
    let mut foreign = old.clone();
    foreign.kernel.as_mut().unwrap().active_play.plan_id = case.candidate.plan_id.clone();
    let mut duplicate = old.clone();
    let terminal = duplicate
        .observations
        .iter()
        .find(|o| matches!(o.kind, conduit_core::ObservationKind::PlanTerminal { .. }))
        .unwrap()
        .clone();
    duplicate.observations.push(terminal.clone());
    let mut replaced_sign = old.clone();
    replaced_sign
        .observations
        .iter_mut()
        .find(|o| o.sign_id == terminal.sign_id)
        .unwrap()
        .sign_id = conduit_core::bind_sign(
        &terminal.host_id,
        &terminal.boot_id,
        Some(&"foreign-play".into()),
        0,
    )
    .sign_id;
    let mut mixed = old.clone();
    let mut other = terminal;
    other.boot_id = "other-boot".into();
    mixed.observations.push(other);
    let mut changed_sequence = old.clone();
    changed_sequence
        .kernel
        .as_mut()
        .unwrap()
        .active_play
        .play_sequence += 1;
    let mut oversized = old.clone();
    oversized.observations.resize(
        STD_REPLAN_PREVIOUS_EVIDENCE_CAPACITY + 1,
        old.observations[0].clone(),
    );
    let mut incomplete = old.clone();
    let k = incomplete.kernel.as_mut().unwrap();
    k.kernel_sign.clear();
    k.kernel_events = 0;
    let mut wrong_map = old.clone();
    wrong_map.kernel.as_mut().unwrap().identity.plan_id = case.candidate.plan_id.clone();
    use conduit_kernel::KernelEventKind as Kind;
    let contradictory = [
        Kind::BackFailed,
        Kind::RunCancelled,
        Kind::SemanticAbnormal,
        Kind::InputAbnormal,
        Kind::StepFuelExceeded,
    ]
    .map(|kind| {
        let mut report = old.clone();
        let k = report.kernel.as_mut().unwrap();
        let mut event = *k.kernel_sign.last().unwrap();
        event.kind = kind;
        event.sequence = k.kernel_sign.len() as u32;
        k.kernel_sign.push(event);
        k.kernel_events += 1;
        report
    });
    let mut wrong_node = old.clone();
    wrong_node
        .kernel
        .as_mut()
        .unwrap()
        .kernel_sign
        .iter_mut()
        .find(|e| e.kind == Kind::BackCompleted)
        .unwrap()
        .node = conduit_kernel::NodeId(1);
    let mut wrong_port = old.clone();
    wrong_port
        .kernel
        .as_mut()
        .unwrap()
        .kernel_sign
        .iter_mut()
        .find(|e| e.kind == Kind::RemoteValueDelivered)
        .unwrap()
        .port = Some(conduit_kernel::PortId(1));
    for invalid in [
        &foreign,
        &duplicate,
        &replaced_sign,
        &mixed,
        &changed_sequence,
        &oversized,
        &incomplete,
        &wrong_map,
        &wrong_node,
        &wrong_port,
    ]
    .into_iter()
    .chain(&contradictory)
    {
        let error = with_request(
            &mut case,
            invalid,
            &inputs(7),
            [100; 3],
            1201,
            |host, request| {
                host.run_reluctant_replacement_to(
                    &mut gate,
                    request,
                    &mut output,
                    &mut std::io::sink(),
                    &mut NoTimer,
                    &mut work(),
                )
            },
        )
        .unwrap_err();
        assert!(matches!(
            error.reason,
            StdReluctantReplanRefusal::PreviousOutcomeUnavailable
        ));
        assert_eq!(
            error.explain_replan(),
            Err(conduit_observatory::CostExplanationRefusal::NoRetainedDecision)
        );
        assert!(error.decision.is_none());
        assert!(output.0.is_empty());
    }
    assert!(with_request(
        &mut case,
        &old,
        &inputs(7),
        [100; 3],
        1201,
        |host, request| host.run_reluctant_replacement_to(
            &mut gate,
            request,
            &mut output,
            &mut std::io::sink(),
            &mut NoTimer,
            &mut work()
        )
    )
    .unwrap()
    .replacement_report
    .is_some());
}
