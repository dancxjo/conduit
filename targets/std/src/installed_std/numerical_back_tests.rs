use super::*;
fn placement() -> PlannedGear {
    placement_for("0")
}
fn placement_for(error: &str) -> PlannedGear {
    placement_for_policy(error, "")
}
fn placement_for_policy(error: &str, policy: &str) -> PlannedGear {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let document = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&format!(
            "plot exact {{\n value: math/realize(request={{value:0.3,maximum-error:{error}}}{policy})\n}}\n")),
        &startup,
    )
    .unwrap();
    let plot = conduit_plot::expand_canonical_plot(&document, "exact", &profiles).unwrap();
    let mut host = crate::StdHost::new();
    host.prepare_numerical_realizations(&plot).unwrap();
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&plot, &hosts).unwrap();
    let map = std::collections::BTreeMap::new();
    conduit_planner::plan_expanded_canonical_with_options(
        &plot,
        &hosts,
        &choices,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &map,
            line_candidates: &std::collections::BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 8192,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
    )
    .unwrap()
    .fragments[0]
        .placements[0]
        .clone()
}
#[test]
fn initialized_factory_rejects_relabelled_or_changed_selected_offer() {
    let correct = placement();
    let back = admitted(&correct).unwrap();
    assert!(back.retained_capacity_bytes() >= back.result_bytes().len());
    assert!(budget(&correct).unwrap().value_bytes > 0);
    let mut invalid = vec![];
    let mut changed = correct.clone();
    changed.artifact_id = "foreign/artifact".into();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.implementation_id = INTEGER.into();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.execution_profile_id = "foreign/profile".into();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.capability_id = "foreign/capability".into();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.outputs.clear();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.semantic_contract.laws.clear();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.limits.max_queue_bytes = 1;
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.realization_properties.clear();
    invalid.push(changed);
    let mut changed = correct.clone();
    changed.configuration.push(changed.configuration[0].clone());
    invalid.push(changed);
    for changed in invalid {
        assert!(admitted(&changed).is_err());
        assert!(budget(&changed).is_err());
    }
    let mut values = HostedValueStore::new(1, 8192, 8192).unwrap();
    assert!(matches!(
        prepare(&correct, &mut values).unwrap(),
        InstalledBack::Numerical(_)
    ));
}

#[test]
fn point_factory_accepts_its_float_but_rejects_relabelled_arithmetic_order() {
    let correct = placement_for("0.000000000000001");
    assert_eq!(correct.implementation_id.as_str(), FLOAT);
    assert!(admitted(&correct).is_ok());
    let source = MathematicalValue::parse_literal("0.3", &mut ExactNumericWork::new(WORK)).unwrap();
    let a = ExactRational::parse_decimal("0.1", &mut ExactNumericWork::new(WORK)).unwrap();
    let b = ExactRational::parse_decimal("0.2", &mut ExactNumericWork::new(WORK)).unwrap();
    let tolerance =
        ExactRational::parse_decimal("0.000000000000001", &mut ExactNumericWork::new(WORK))
            .unwrap();
    let custom = PreparedNumericalRealization::prepare_binary64(
        &source,
        &[
            Binary64Operation::Constant(Box::new(a)),
            Binary64Operation::Constant(Box::new(b)),
            Binary64Operation::Add { left: 0, right: 1 },
        ],
        Binary64Rounding::NearestTiesEven,
        tolerance,
        Binary64AlgorithmLimits {
            maximum_steps: 32,
            maximum_retained_bytes: 1_000_000,
        },
        &mut ExactNumericWork::new(WORK),
    )
    .unwrap();
    let relabelled = offer(&custom).unwrap();
    let mut forged = correct;
    forged.capability_id = relabelled.capability_id;
    forged.realization_properties = relabelled.realization_properties;
    assert!(
        admitted(&forged).is_err(),
        "a point implementation cannot claim a different valid arithmetic program"
    );
}

fn demand_for(
    representation: NumericalRepresentationDemand,
    work: u64,
    backing: usize,
) -> NumericalDemandPolicy {
    NumericalDemandPolicy::Explicit(Box::new(NumericalConsumerDemand {
        precision: NumericalPrecisionDemand::Inherited,
        range: NumericalRangeDemand::Unrestricted,
        representation,
        rounding: None,
        overflow: NumericalOverflowDemand::Refuse,
        reproducibility: NumericalReproducibilityDemand::CanonicalCertificateReplay,
        maximum_admitted_limb_work: work,
        maximum_retained_payload_bytes: backing,
    }))
}

#[test]
fn demand_preflights_real_backing_and_work_without_losing_eligible_alternative() {
    let source = MathematicalValue::parse_literal("0.3", &mut ExactNumericWork::new(WORK)).unwrap();
    let request = NumericalRealizationRequest::new(source.clone(), ExactRational::ONE).unwrap();
    let exact = PreparedNumericalRealization::prepare(
        &source,
        NumericalAlgorithm::ExactRational,
        ExactRational::ONE,
        &mut ExactNumericWork::new(1),
    )
    .unwrap();
    let exact_bytes = exact.retained_payload_bytes();
    assert_eq!(
        PreparedNumericalRealization::closed_retained_payload_bound(
            &source,
            NumericalAlgorithm::ExactRational
        ),
        exact_bytes
    );
    let offered = offers(
        &request,
        &demand_for(NumericalRepresentationDemand::Any, 1, exact_bytes),
    )
    .unwrap();
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].implementation.implementation_id.as_str(), EXACT);
    let exact_only = offers(
        &request,
        &demand_for(
            NumericalRepresentationDemand::ExactRational,
            1,
            exact_bytes - 1,
        ),
    )
    .unwrap_err();
    assert!(exact_only.contains("Backing"), "{exact_only}");
    let algorithm = NumericalAlgorithm::Binary64 {
        rounding: Binary64Rounding::NearestTiesEven,
    };
    let prepared = PreparedNumericalRealization::prepare(
        &source,
        algorithm,
        ExactRational::ONE,
        &mut ExactNumericWork::new(WORK),
    )
    .unwrap();
    let bytes = prepared.retained_payload_bytes();
    let spent = prepared.spent_limb_work();
    assert!(spent > 0);
    assert_eq!(
        PreparedNumericalRealization::closed_retained_payload_bound(&source, algorithm),
        bytes
    );
    let demand = demand_for(NumericalRepresentationDemand::Binary64, spent, bytes);
    let offered = offers(&request, &demand).unwrap();
    assert_eq!(offered.len(), 1);
    let picked = PreparedNumericalRealization::from_property(
        &offered[0].realization_properties[0],
        &mut ExactNumericWork::new(WORK),
    )
    .unwrap();
    assert_eq!(picked.admitted_limb_work(), spent);
    assert_eq!(picked.spent_limb_work(), spent);
    let error = offers(
        &request,
        &demand_for(NumericalRepresentationDemand::Binary64, spent - 1, bytes),
    )
    .unwrap_err();
    assert!(error.contains("WorkLimit"), "{error}");
    assert!(offers(
        &request,
        &demand_for(NumericalRepresentationDemand::Binary64, spent, bytes - 1)
    )
    .unwrap_err()
    .contains("Backing"));
}

#[test]
fn changed_canonical_consumer_policy_cannot_reuse_the_prior_selected_receipt() {
    let tolerance = "0.000000000000001";
    let ordinary = placement_for(tolerance);
    assert_eq!(ordinary.implementation_id.as_str(), FLOAT);
    let exact = placement_for_policy(tolerance, ",numerical-demand=precision-only(exact(empty))");
    assert_eq!(exact.implementation_id.as_str(), EXACT);
    let stronger = exact
        .configuration
        .iter()
        .find(|e| e.key == NUMERICAL_DEMAND_KEY)
        .unwrap()
        .clone();
    let mut changed = ordinary;
    *changed
        .configuration
        .iter_mut()
        .find(|e| e.key == NUMERICAL_DEMAND_KEY)
        .unwrap() = stronger;
    let why = admitted(&changed)
        .map(|_| ())
        .expect_err("changed explicit policy must refuse its old actual error");
    assert!(why.contains("ToleranceExceeded"), "{why}");
    assert!(budget(&changed).is_err());
}

#[test]
fn actual_resealed_consuming_fore_cannot_admit_old_numeric_result() {
    use crate::host_execution::scalar_tape_fixture::{NoTimer, Outputs};
    let ordinary="plot main {\n value: math/realize(request={value:0.3,maximum-error:0.000000000000001})\n show: face/numerical-result(\"Display\")\n value.result >> show.input\n}.\n";
    let strict = ordinary.replace(
        "face/numerical-result(\"Display\")",
        "face/numerical-result(label=\"Display\",numerical-demand=precision-only(exact(empty)))",
    );
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let expand = |source: &str| {
        let document = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(source),
            &startup,
        )
        .unwrap();
        conduit_plot::expand_canonical_plot(&document, "main", &profiles).unwrap()
    };
    let plot = expand(ordinary);
    let strict = expand(&strict);
    let mut host = crate::StdHost::new();
    host.prepare_numerical_realizations(&plot).unwrap();
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&plot, &hosts).unwrap();
    let plan = conduit_planner::plan_expanded_canonical(
        &plot,
        &hosts,
        &choices,
        &[BaseImplementationId::from("conduit.base/local@1")],
    )
    .unwrap();
    let mut fragment = plan.fragments[0].clone();
    let producer = fragment
        .placements
        .iter()
        .find(|g| g.kind_id.as_str() == NUMERICAL_REALIZE_KIND)
        .unwrap();
    assert_eq!(producer.implementation_id.as_str(), FLOAT);
    let face = fragment
        .placements
        .iter_mut()
        .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_FACE_KIND)
        .unwrap();
    let checked = strict
        .gears
        .iter()
        .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_FACE_KIND)
        .unwrap();
    face.configuration.clone_from(&checked.configuration);
    let plan = seal_plan_with_completion(
        PlotIdentity {
            source_document_id: plan.source_document_id,
            checked_plot_id: plan.checked_plot_id,
            expanded_plot_id: plan.expanded_plot_id,
        },
        plan.completion_policy,
        vec![fragment],
    );
    assert!(verify_plan(&plan));
    let mut outputs = Outputs(Vec::new());
    let mut output = Vec::new();
    // Std writes the operator's proposed Plan report before attempting reservation.
    // A refusal may produce that report, but never a Play, Sign or Fore payload.
    let mut expected_report = Vec::new();
    crate::write_operator_report(
        &mut expected_report,
        host.advertisement(),
        &plan.fragments[0].plan_id,
        &plan.fragments[0],
    )
    .unwrap();
    let next_play = host.next_kernel_play_sequence;
    let error = host
        .run_external_plot_to(
            plan.fragments[0].clone(),
            &[],
            &mut outputs,
            &mut output,
            &mut NoTimer,
        )
        .expect_err("original offer cannot meet the changed consuming Fore");
    assert!(error.contains("ToleranceExceeded"), "{error}");
    assert!(outputs.0.is_empty());
    assert_eq!(output, expected_report);
    assert_eq!(host.next_kernel_play_sequence, next_play);
}
