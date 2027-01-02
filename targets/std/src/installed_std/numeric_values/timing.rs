//! Join bounded worker samples to the same retired Plan's node map.
//! Never infer timing from the number of admitted regions.
use super::*;
use conduit_observatory::lane_evidence::{LinuxSteps, StepSample};
use conduit_plan_lowering::execution_regions::{ExecutionRegionLimits, PreparedExecutionRegions};

impl NumericValueRun {
    /// Historical measurements for a pair of committed transforms only.
    pub fn transform_steps(&self) -> Option<Box<LinuxSteps>> {
        let retired = &self.report.retirement;
        let plan = retired.plan.as_ref()?;
        let [part] = plan.fragments.as_slice() else {
            return None;
        };
        if self.report.outcome != RegionRunOutcome::Drained || !LinuxSteps::supports(plan) {
            return None;
        }
        let prepared = PreparedExecutionRegions::prepare(
            plan,
            &part.fragment_id,
            ExecutionRegionLimits {
                maximum_regions: 4,
                maximum_lanes: 4,
                maximum_nodes: 12,
                maximum_cords: 8,
            },
        )
        .ok()?;
        let mut samples = Vec::with_capacity(2);
        for worker in &retired.workers {
            for s in worker.timing.samples.iter().flatten() {
                let node = *worker.original_nodes.get(usize::from(s.node.0))?;
                let id = prepared.lowered().identity.placement_for_node(node)?;
                let p = part.placements.iter().find(|p| p.placement_id == *id)?;
                if p.kind_id.as_str() != "numeric/real-dft320" {
                    continue;
                }
                let committed = s.completed?;
                if !worker.local_signs.iter().any(|e| {
                    e.node == s.node
                        && e.sequence == committed
                        && e.kind == conduit_kernel::KernelEventKind::BackCompleted
                }) || !worker.local_signs.iter().any(|e| {
                    e.node == s.node
                        && e.sequence == s.sequence
                        && e.kind == conduit_kernel::KernelEventKind::ValueConsumed
                }) || samples.len() >= 2
                {
                    return None;
                }
                samples.push(StepSample {
                    region: worker.region_id.clone()?,
                    placement: id.clone(),
                    queued_ns: s.queued_ns,
                    consumed: s.sequence,
                    completed: committed,
                    time: s.time,
                });
            }
        }
        let pool = &part.execution_regions.first()?.lane_resource.pool_id;
        let before = retired
            .admission_observations
            .iter()
            .find(|o| &o.pool_id == pool)?;
        let held = self.report.held.iter().find(|o| &o.pool_id == pool)?;
        Some(Box::new(LinuxSteps {
            play: retired.active_play.clone()?,
            reservation: [before.clone(), held.clone()],
            samples: samples.try_into().ok()?,
        }))
    }
}
