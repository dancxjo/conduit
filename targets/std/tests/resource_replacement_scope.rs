//! Local transfer observations cannot stand in for replacement-Boot evidence.
#[allow(dead_code, unused_imports)]
#[path = "../examples/resource_replacement_cost/fixture.rs"]
mod actual_cases;
use conduit_core::ExactNumericWork;
use conduit_planner::resource_cost::{ReplacementCostFacts, ReplacementCostRefusal};
#[test]
fn independently_planned_boots_require_another_transfer_profile() {
    let old = actual_cases::Cases::new().unwrap();
    let new = actual_cases::Cases::new().unwrap();
    assert_eq!(old.previous.checked_plot_id, new.previous.checked_plot_id);
    assert_ne!(old.host.boot_id, new.host.boot_id);
    assert!(matches!(
        ReplacementCostFacts::admit(
            &old.previous,
            &old.previous.fragments[0].placements[0],
            &new.previous,
            &new.previous.fragments[0].placements[0],
            [None; 5],
            &[],
            &[],
            &mut ExactNumericWork::new(100_000_000),
        ),
        Err(ReplacementCostRefusal::UnsupportedTransfer)
    ));
}

#[test]
fn resealed_candidate_cannot_change_the_completion_contract() {
    use conduit_core::{
        seal_plan_with_completion, verify_plan, PlanCompletionPolicy, PlotIdentity,
    };
    let case = actual_cases::Cases::new().unwrap();
    let original = &case.candidate;
    let policy = match original.completion_policy {
        PlanCompletionPolicy::Live => PlanCompletionPolicy::SemanticCompletion,
        PlanCompletionPolicy::SemanticCompletion => PlanCompletionPolicy::Live,
    };
    let changed = seal_plan_with_completion(
        PlotIdentity {
            source_document_id: original.source_document_id.clone(),
            checked_plot_id: original.checked_plot_id.clone(),
            expanded_plot_id: original.expanded_plot_id.clone(),
        },
        policy,
        original.fragments.clone(),
    );
    assert!(verify_plan(&changed));
    assert_ne!(changed.plan_id, original.plan_id);
    assert!(matches!(
        ReplacementCostFacts::admit(
            &case.previous,
            &case.previous.fragments[0].placements[0],
            &changed,
            &changed.fragments[0].placements[0],
            [None; 5],
            &[],
            &[],
            &mut ExactNumericWork::new(100_000_000)
        ),
        Err(ReplacementCostRefusal::LogicalWorkChanged)
    ));
}
