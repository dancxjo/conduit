//! Compare the same decision on borrowed facts and independent fresh admission.
//! The clock data is controlled. Elapsed time is diagnostic, never a pass gate.
use super::*;
use std::time::Instant;

fn compare(
    request: &StdReluctantReplanRequest<'_>,
    rebuild: bool,
) -> (ReluctantReplanDecision, u64, u128) {
    let mut meter = work();
    let mut gate = ReluctantReplanGate::default();
    let facts = request.costs;
    let (old, new) = facts.gears();
    let start = Instant::now();
    let cold;
    let costs = if rebuild {
        cold = ReplacementCostFacts::admit(
            facts.previous(),
            old,
            facts.candidate(),
            new,
            facts.components().map(Some),
            facts.residences(),
            std::slice::from_ref(request.context),
            &mut meter,
        )
        .unwrap();
        &cold
    } else {
        facts
    };
    let decision = gate
        .evaluate(
            request.policy,
            costs,
            request.observations,
            request.context,
            &mut meter,
        )
        .unwrap();
    (decision, meter.spent(), start.elapsed().as_nanos())
}

fn compare_pairs(request: &StdReluctantReplanRequest<'_>, replace: bool) -> String {
    let mut retained = Vec::new();
    let mut rebuilt = Vec::new();
    let mut expected = None;
    for i in 0..9 {
        let first = compare(request, i % 2 == 0);
        let second = compare(request, i % 2 != 0);
        let (warm, cold) = if i % 2 == 0 {
            (second, first)
        } else {
            (first, second)
        };
        assert_eq!(format!("{:?}", warm.0), format!("{:?}", cold.0));
        assert_eq!(warm.0.recommends_replacement(), replace);
        assert_eq!(warm.1, warm.0.arithmetic_work_spent);
        assert!(warm.1 < cold.1);
        retained.push(warm.2);
        rebuilt.push(cold.2);
        expected = Some((warm.0, warm.1, cold.1));
    }
    let (decision, warm_work, cold_work) = expected.unwrap();
    eprintln!("replace={replace} retained_work={warm_work} rebuilt_work={cold_work} retained_ns={retained:?} rebuilt_ns={rebuilt:?}");
    format!("{decision:?}")
}

#[test]
fn matched_decisions_on_the_same_installed_request() {
    for (load, replace) in [([100; 3], true), ([100, 11, 100], false)] {
        let mut case = case();
        let old = old_run(&mut case);
        let prior = format!("{old:?}");
        let mut outputs = Outputs::default();
        let mut expected_decision = String::new();
        let result = with_request(&mut case, &old, &inputs(7), load, 1201, |host, request| {
            expected_decision = compare_pairs(&request, replace);
            // Only the owning entry may execute, and only once for this new input.
            host.run_reluctant_replacement_to(
                &mut ReluctantReplanGate::default(),
                request,
                &mut outputs,
                &mut Vec::new(),
                &mut NoTimer,
                &mut work(),
            )
        })
        .unwrap();
        assert_eq!(expected_decision, format!("{:?}", result.decision));
        assert_eq!(result.replacement_report.is_some(), replace);
        assert!(result.explain_replan().is_ok());
        assert_eq!(format!("{old:?}"), prior);
        assert_eq!(outputs.0.len(), usize::from(replace));
        if replace {
            assert_eq!(&*outputs.0[0].bytes, &231u64.to_le_bytes());
        }
    }
}

#[test]
fn dependency_refusals_match_fresh_admission_before_the_latch() {
    let mut case = case();
    let old = old_run(&mut case);
    with_request(
        &mut case,
        &old,
        &inputs(7),
        [100; 3],
        1201,
        |installed, request| {
            let facts = request.costs;
            let (old, new) = facts.gears();
            let context = request.context;
            let mut gate = ReluctantReplanGate::default();
            let check = |gate: &mut ReluctantReplanGate, current: &CostEvaluationContext<'_>| {
                gate.evaluate(
                    request.policy,
                    facts,
                    request.observations,
                    current,
                    &mut work(),
                )
            };
            let mut refuse = |current: CostEvaluationContext<'_>,
                              reason: ReplacementCostRefusal| {
                let rebuilt = ReplacementCostFacts::admit(
                    facts.previous(),
                    old,
                    facts.candidate(),
                    new,
                    facts.components().map(Some),
                    facts.residences(),
                    std::slice::from_ref(&current),
                    &mut work(),
                );
                assert_eq!(rebuilt.err().as_ref(), Some(&reason));
                assert_eq!(
                    check(&mut gate, &current).unwrap_err(),
                    ReluctantReplanRefusal::Replacement(reason)
                );
            };
            let scope =
                |change| ReplacementCostRefusal::Evidence(CostEvidenceRefusal::Scope(change));
            let mut foreign = context.host.clone();
            foreign.host_id = "foreign-owner".into();
            refuse(
                CostEvaluationContext {
                    host: &foreign,
                    ..*context
                },
                ReplacementCostRefusal::MissingContext,
            );
            let mut restarted = context.host.clone();
            restarted.boot_id = "new-boot".into();
            refuse(
                CostEvaluationContext {
                    host: &restarted,
                    ..*context
                },
                scope(CostScopeChange::Boot),
            );
            let mut newer = context.host.clone();
            newer.offer_generation.0 += 1;
            refuse(
                CostEvaluationContext {
                    host: &newer,
                    ..*context
                },
                scope(CostScopeChange::OfferGeneration),
            );
            let mut missing = context.host.clone();
            missing
                .capabilities
                .retain(|c| c.capability_id != new.capability_id);
            refuse(
                CostEvaluationContext {
                    host: &missing,
                    ..*context
                },
                scope(CostScopeChange::Offer),
            );
            refuse(
                CostEvaluationContext {
                    calibrations: &[],
                    ..*context
                },
                scope(CostScopeChange::Calibration),
            );
            refuse(
                CostEvaluationContext {
                    now: facts.components()[0].source().window().expires(),
                    ..*context
                },
                ReplacementCostRefusal::Evidence(CostEvidenceRefusal::Stale),
            );

            let revisions = [context.calibrations[0]; MAXIMUM_REPLACEMENT_COST_HOSTS + 1];
            let oversized = CostEvaluationContext {
                calibrations: &revisions,
                ..*context
            };
            let mut meter = work();
            assert_eq!(
                gate.evaluate(
                    request.policy,
                    facts,
                    request.observations,
                    &oversized,
                    &mut meter
                )
                .unwrap_err(),
                ReluctantReplanRefusal::Capacity
            );
            assert_eq!(meter.spent(), 0);

            // The policy can compare unchanged subjects despite unrelated inventory.
            // The installed executor still requires its own exact current advertisement.
            let mut other = context.host.clone();
            let mut extra = other.capabilities[0].clone();
            extra.capability_id = "other-capability".into();
            other.capabilities.push(extra);
            let current = CostEvaluationContext {
                host: &other,
                ..*context
            };
            let decision = check(&mut gate, &current).unwrap();
            assert!(decision.recommends_replacement());
            let mut outputs = Outputs::default();
            let error = installed
                .run_reluctant_replacement_to(
                    &mut ReluctantReplanGate::default(),
                    StdReluctantReplanRequest {
                        context: &current,
                        ..request
                    },
                    &mut outputs,
                    &mut Vec::new(),
                    &mut NoTimer,
                    &mut work(),
                )
                .unwrap_err();
            assert!(matches!(
                error.reason,
                StdReluctantReplanRefusal::CurrentOfferChanged
            ));
            assert!(outputs.0.is_empty());
        },
    );
}
