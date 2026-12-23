use super::*;
use conduit_core::{
    bind_active_play, bind_sign, seal_plan_with_realization_backs_and_completion,
    ExternalEffectBehavior, KindSemanticLaw, PlotIdentity, ReplayBehavior, SemanticDependence,
    SuspensionBehavior, TemporalStateBehavior, VariabilityBehavior,
};
use conduit_planner::{
    admit_realization_recovery, RealizationInvalidation, RealizationRecoveryOutcome,
    RealizationRecoveryRefusal, RealizationReplanOutcome, RecoveryPlanningOutcome,
};

fn pure_laws() -> Vec<KindSemanticLaw> {
    vec![
        KindSemanticLaw::ExternalEffects(ExternalEffectBehavior::None),
        KindSemanticLaw::TemporalState(TemporalStateBehavior::None),
        KindSemanticLaw::TimeDependence(SemanticDependence::None),
        KindSemanticLaw::RandomDependence(SemanticDependence::None),
        KindSemanticLaw::ResourceDependence(SemanticDependence::None),
        KindSemanticLaw::Suspension(SuspensionBehavior::Never),
        KindSemanticLaw::Variability(VariabilityBehavior::DeterministicFromInputs),
        KindSemanticLaw::Replay(ReplayBehavior::Exact),
    ]
}

fn selected_http(plan: &conduit_core::Plan) -> &conduit_core::PlannedGear {
    plan.fragments
        .iter()
        .flat_map(|fragment| &fragment.placements)
        .find(|placement| placement.kind_id.as_str() == HTTP)
        .expect("HTTP placement")
}

fn selected_lines(
    plan: &conduit_core::Plan,
    placement_id: &conduit_core::PlacementId,
) -> Vec<LineId> {
    let mut lines = plan
        .fragments
        .iter()
        .flat_map(|fragment| &fragment.connections)
        .filter(|connection| {
            &connection.source_placement_id == placement_id
                || &connection.sink_placement_id == placement_id
        })
        .filter_map(|connection| connection.selected_line.as_ref())
        .map(|line| line.line_id.clone())
        .collect::<Vec<_>>();
    lines.sort();
    lines.dedup();
    lines
}

fn with_pure_http_contract(mut plan: conduit_core::Plan) -> conduit_core::Plan {
    for placement in plan
        .fragments
        .iter_mut()
        .flat_map(|fragment| &mut fragment.placements)
        .filter(|placement| placement.kind_id.as_str() == HTTP)
    {
        placement.semantic_contract.laws = pure_laws();
    }
    reseal(plan)
}

fn reseal(plan: conduit_core::Plan) -> conduit_core::Plan {
    seal_plan_with_realization_backs_and_completion(
        PlotIdentity {
            source_document_id: plan.source_document_id,
            checked_plot_id: plan.checked_plot_id,
            expanded_plot_id: plan.expanded_plot_id,
        },
        plan.completion_policy,
        plan.realization_backs,
        plan.fragments,
    )
}

fn invalidation(
    plan: &conduit_core::Plan,
    play: &conduit_core::ActivePlayIdentity,
) -> RealizationInvalidation {
    let placement = selected_http(plan);
    RealizationInvalidation {
        placement_id: placement.placement_id.clone(),
        host_id: placement.host_id.clone(),
        boot_id: placement.boot_id.clone(),
        offer_generation: placement.offer_generation,
        implementation_id: placement.implementation_id.clone(),
        selected_line_ids: selected_lines(plan, &placement.placement_id),
        supporting_sign: bind_sign(&play.host_id, &play.boot_id, Some(&play.active_play_id), 9),
    }
}

#[test]
fn exact_loss_and_checked_move_admit_a_distinct_plan_and_play() {
    let (_, plan_a) = plan_with_http_part(host("b", &[HTTP, DECODE]));
    let (_, plan_b) = plan_with_http_part(host("c", &[HTTP, DECODE]));
    let plan_a = with_pure_http_contract(plan_a);
    let plan_b = with_pure_http_contract(plan_b);
    let old = selected_http(&plan_a);
    let replacement = selected_http(&plan_b);
    let play_a = bind_active_play(&plan_a.plan_id, &old.host_id, &old.boot_id, 3);
    let play_b = bind_active_play(
        &plan_b.plan_id,
        &replacement.host_id,
        &replacement.boot_id,
        4,
    );
    let outcome = admit_realization_recovery(
        &plan_a,
        &play_a,
        invalidation(&plan_a, &play_a),
        RecoveryPlanningOutcome::Planned(RealizationReplanOutcome::Replacement {
            previous_plan_id: plan_a.plan_id.clone(),
            plan: plan_b.clone(),
        }),
        Some(play_b.clone()),
    )
    .expect("exact pure movement is admitted");

    let RealizationRecoveryOutcome::Replacement { plan, evidence } = outcome else {
        panic!("available admitted alternative must replace")
    };
    assert_eq!(plan.plan_id, plan_b.plan_id);
    assert_ne!(evidence.previous_plan_id, plan.plan_id);
    assert_ne!(evidence.previous_play.active_play_id, play_b.active_play_id);
    assert_eq!(evidence.replacement_play.as_ref(), Some(&play_b));
    assert_eq!(
        evidence.invalidation.implementation_id,
        old.implementation_id
    );
    assert!(!evidence.invalidation.selected_line_ids.is_empty());
    assert_eq!(
        evidence.accept_completion(&play_a),
        Err(RealizationRecoveryRefusal::StaleCompletion)
    );
    assert_eq!(evidence.accept_completion(&play_b), Ok(()));
}

#[test]
fn missing_replacement_laws_refuse_even_when_original_work_is_movable() {
    let (_, a) = plan_with_http_part(host("b", &[HTTP, DECODE]));
    let (_, b) = plan_with_http_part(host("c", &[HTTP, DECODE]));
    assert!(matches!(
        recover(&with_pure_http_contract(a), b),
        Err(RealizationRecoveryRefusal::Transformation(
            conduit_core::TransformationRefusal::SemanticFacts(_)
        ))
    ));
}

#[test]
fn no_admitted_alternative_is_an_explicit_terminal_not_a_hidden_retry() {
    let (_, plan_a) = plan_with_http_part(host("b", &[HTTP, DECODE]));
    let old = selected_http(&plan_a);
    let play_a = bind_active_play(&plan_a.plan_id, &old.host_id, &old.boot_id, 3);
    let outcome = admit_realization_recovery(
        &plan_a,
        &play_a,
        invalidation(&plan_a, &play_a),
        RecoveryPlanningOutcome::NoAdmittedAlternative {
            reason: "no semantically substitutable admitted Back remains".into(),
        },
        None,
    )
    .expect("ordinary exhaustion is represented exactly");
    let RealizationRecoveryOutcome::NoAdmittedAlternative { reason, evidence } = outcome else {
        panic!("loss without B must not claim replacement")
    };
    assert!(reason.contains("no semantically substitutable"));
    assert_eq!(evidence.replacement_plan_id, None);
    assert_eq!(evidence.replacement_play, None);
    assert_eq!(
        evidence.accept_completion(&play_a),
        Err(RealizationRecoveryRefusal::StaleCompletion)
    );
}

#[test]
fn mismatched_provider_or_line_truth_cannot_invalidate_the_selected_realization() {
    let (_, plan_a) = plan_with_http_part(host("b", &[HTTP, DECODE]));
    let old = selected_http(&plan_a);
    let play_a = bind_active_play(&plan_a.plan_id, &old.host_id, &old.boot_id, 3);
    let mut wrong = invalidation(&plan_a, &play_a);
    wrong.implementation_id = ImplementationId::from("test/not-selected@1");
    assert_eq!(
        admit_realization_recovery(
            &plan_a,
            &play_a,
            wrong,
            RecoveryPlanningOutcome::NoAdmittedAlternative {
                reason: "none".into()
            },
            None,
        ),
        Err(RealizationRecoveryRefusal::InvalidationDoesNotMatchPlan)
    );

    let mut wrong = invalidation(&plan_a, &play_a);
    wrong.selected_line_ids.clear();
    assert_eq!(
        admit_realization_recovery(
            &plan_a,
            &play_a,
            wrong,
            RecoveryPlanningOutcome::NoAdmittedAlternative {
                reason: "none".into()
            },
            None,
        ),
        Err(RealizationRecoveryRefusal::InvalidLineEvidence)
    );
}

fn recover(
    a: &conduit_core::Plan,
    b: conduit_core::Plan,
) -> Result<RealizationRecoveryOutcome, RealizationRecoveryRefusal> {
    let old = selected_http(a);
    let new = selected_http(&b);
    let play_a = bind_active_play(&a.plan_id, &old.host_id, &old.boot_id, 3);
    let play_b = bind_active_play(&b.plan_id, &new.host_id, &new.boot_id, 4);
    admit_realization_recovery(
        a,
        &play_a,
        invalidation(a, &play_a),
        RecoveryPlanningOutcome::Planned(RealizationReplanOutcome::Replacement {
            previous_plan_id: a.plan_id.clone(),
            plan: b,
        }),
        Some(play_b),
    )
}

#[test]
fn replacement_cannot_supply_missing_laws_for_the_lost_work() {
    let (_, a) = plan_with_http_part(host("b", &[HTTP, DECODE]));
    let (_, b) = plan_with_http_part(host("c", &[HTTP, DECODE]));
    assert!(matches!(
        recover(&a, with_pure_http_contract(b)),
        Err(RealizationRecoveryRefusal::Transformation(
            conduit_core::TransformationRefusal::SemanticFacts(_)
        ))
    ));
}

#[test]
fn individually_movable_contracts_must_still_agree() {
    let (_, a) = plan_with_http_part(host("b", &[HTTP, DECODE]));
    let (_, b) = plan_with_http_part(host("c", &[HTTP, DECODE]));
    let a = with_pure_http_contract(a);
    let mut b = with_pure_http_contract(b);
    let gear = b
        .fragments
        .iter_mut()
        .flat_map(|f| &mut f.placements)
        .find(|p| p.kind_id.as_str() == HTTP)
        .unwrap();
    let time = gear
        .semantic_contract
        .laws
        .iter_mut()
        .find(|law| matches!(law, KindSemanticLaw::TimeDependence(_)))
        .unwrap();
    *time = KindSemanticLaw::TimeDependence(SemanticDependence::ExplicitInput);
    conduit_core::derive_planned_transformation_eligibility(gear)
        .unwrap()
        .require(conduit_core::WorkTransformation::Move)
        .unwrap();
    assert_eq!(
        recover(&a, reseal(b)),
        Err(RealizationRecoveryRefusal::ReplacementNotSemanticallySubstitutable)
    );
}

#[test]
fn recovery_requires_the_original_seal_and_canonical_play_and_sign_identities() {
    let (_, a) = plan_with_http_part(host("b", &[HTTP, DECODE]));
    let (_, b) = plan_with_http_part(host("c", &[HTTP, DECODE]));
    let a = with_pure_http_contract(a);
    let b = with_pure_http_contract(b);
    let old = selected_http(&a);
    let new = selected_http(&b);
    let play_a = bind_active_play(&a.plan_id, &old.host_id, &old.boot_id, 3);
    let play_b = bind_active_play(&b.plan_id, &new.host_id, &new.boot_id, 4);
    let attempt = |before, loss, after| {
        admit_realization_recovery(
            &a,
            before,
            loss,
            RecoveryPlanningOutcome::Planned(RealizationReplanOutcome::Replacement {
                previous_plan_id: a.plan_id.clone(),
                plan: b.clone(),
            }),
            Some(after),
        )
    };
    let loss = invalidation(&a, &play_a);
    let mut stale = play_a.clone();
    stale.play_sequence += 1;
    assert_eq!(
        attempt(&stale, loss.clone(), play_b.clone()),
        Err(RealizationRecoveryRefusal::InvalidPreviousPlay)
    );
    let mut stale = play_b.clone();
    stale.play_sequence += 1;
    assert_eq!(
        attempt(&play_a, loss.clone(), stale),
        Err(RealizationRecoveryRefusal::InvalidReplacementPlay)
    );
    let mut bad_sign = loss;
    bad_sign.supporting_sign.sequence += 1;
    assert_eq!(
        attempt(&play_a, bad_sign, play_b),
        Err(RealizationRecoveryRefusal::InvalidInvalidationSign)
    );

    let mut changed = a;
    changed.fragments[0].placements[0].artifact_id = "test/unsealed".into();
    assert_eq!(
        recover(&changed, b),
        Err(RealizationRecoveryRefusal::InvalidPreviousPlay)
    );
}

#[test]
fn a_selected_base_or_pool_prevents_independent_movement() {
    use conduit_core::{
        derive_planned_transformation_eligibility, BaseEnforcementClass, BaseProviderBinding,
        TransformationRefusal, WorkTransformation,
    };
    let (_, plan) = plan_with_http_part(host("b", &[HTTP, DECODE]));
    let plan = with_pure_http_contract(plan);
    let mut placement = selected_http(&plan).clone();
    let movement = |gear: &conduit_core::PlannedGear| {
        derive_planned_transformation_eligibility(gear)
            .and_then(|facts| facts.require(WorkTransformation::Move))
    };
    assert_eq!(movement(&placement), Ok(()));
    placement.base = Some(BaseProviderBinding {
        base_id: "test/base".into(),
        provider_instance_id: "test/instance".into(),
        provider_generation: 1,
        implementation_id: "test/provider".into(),
        mechanism_family: "test/mechanism".into(),
        enforcement_class: BaseEnforcementClass::Cooperative,
    });
    assert_eq!(
        movement(&placement),
        Err(TransformationRefusal::BackResource)
    );
    placement.base = None;
    placement.pool_references.push("test/pool".into());
    assert_eq!(
        movement(&placement),
        Err(TransformationRefusal::BackResource)
    );
}

#[test]
fn observable_work_on_either_side_refuses_movement_before_substitution() {
    let (_, a) = plan_with_http_part(host("b", &[HTTP, DECODE]));
    let (_, b) = plan_with_http_part(host("c", &[HTTP, DECODE]));
    let a = with_pure_http_contract(a);
    let b = with_pure_http_contract(b);
    let observable = |mut plan: conduit_core::Plan| {
        let gear = plan
            .fragments
            .iter_mut()
            .flat_map(|f| &mut f.placements)
            .find(|p| p.kind_id.as_str() == HTTP)
            .unwrap();
        gear.semantic_contract.laws[0] =
            KindSemanticLaw::ExternalEffects(ExternalEffectBehavior::Observable);
        reseal(plan)
    };
    for result in [
        recover(&observable(a.clone()), b.clone()),
        recover(&a, observable(b)),
    ] {
        assert_eq!(
            result.unwrap_err(),
            RealizationRecoveryRefusal::Transformation(
                conduit_core::TransformationRefusal::ExternalEffect
            )
        );
    }
}
