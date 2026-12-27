#![no_std]

extern crate alloc;

mod admission_display;
mod causal_explanation;
mod clock_quality;
mod cost_comparison_explanation;
mod cost_explanation;
mod cost_plan_explanation;
pub use cost_plan_explanation::{render_cost_planned_realizations, render_cost_planning_refusal};
mod cost_policy_explanation;
mod evidence_lineage;
mod execution_artifact;
pub mod lane_evidence;
mod model;
mod pool_dispatch_explanation;
pub use pool_dispatch_explanation::render_pool_dispatch;
mod pool_cost_explanation;
pub use pool_cost_explanation::render_pool_cost_selection;
mod printing;
pub use printing::*;
mod projection;
mod render;
mod replan_explanation;
pub use replan_explanation::{render_replan, ReplanExecution};
mod sound;
mod usefulness;
mod validation;

pub use causal_explanation::*;
pub use clock_quality::*;
pub use cost_explanation::*;
pub use evidence_lineage::*;
pub use execution_artifact::*;
pub use model::*;
pub use projection::{build_report, unsupported_state, SNAPSHOT_SCHEMA};
pub use render::render_text_report;
pub use sound::*;
pub use usefulness::*;
pub use validation::validate_snapshot;

#[cfg(test)]
mod causal_explanation_tests;
#[cfg(test)]
mod clock_quality_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod usefulness_tests;

#[cfg(test)]
mod cost_explanation_tests;

#[cfg(test)]
mod cost_hard_refusal_tests;
#[cfg(test)]
mod cost_work_estimate_tests;

#[cfg(test)]
mod cost_plan_explanation_tests;

#[cfg(test)]
mod pool_cost_explanation_tests;

mod global_placement_explanation;
pub use global_placement_explanation::{
    render_global_placement_comparison, render_scoped_response,
};

#[cfg(test)]
mod global_placement_budget_tests;
#[cfg(test)]
mod global_placement_explanation_tests;

#[cfg(test)]
mod global_placement_transfer_tests;

#[cfg(test)]
mod fusion_tests;
