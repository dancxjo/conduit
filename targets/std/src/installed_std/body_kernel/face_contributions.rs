//! Correlate admitted Face projectors with the scheduler's actual installed Backs.
use super::*;
use crate::body_execution::face_contribution::FaceContributionContext;
use crate::installed_std::face_contribution_route::{is_face_contribution_call, InstalledFaceRoute};
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};

impl BodyKernel<'_> {
    pub(crate) fn prepare_face_contribution_routes(
        &mut self,
        wake: &Wake,
        plan: &BodyPlan,
        play: &BodyPlayIdentity,
        host: &conduit_core::HostAdvertisement,
        has_observer: bool,
    ) -> Result<(), String> {
        let projects = self
            .operations
            .iter()
            .filter(|operation| operation.call.0 == 0 && is_face_contribution_call(operation));
        if !has_observer && projects.clone().next().is_some() {
            return Err("Face contribution requires an installed observer".into());
        }
        let mut routes = Vec::with_capacity(projects.clone().count());
        for operation in projects {
            let (partition, placement_id) = self
                .partitions
                .iter()
                .find_map(|partition| {
                    partition
                        .placement_for_node(operation.node)
                        .map(|placement| (partition, placement))
                })
                .ok_or("Face contribution project call has no lowered placement")?;
            let placement = plan
                .plots
                .iter()
                .filter(|plot| plot.plan.plan_id == partition.plan_id)
                .flat_map(|plot| &plot.plan.fragments)
                .filter(|fragment| fragment.fragment_id == partition.fragment_id)
                .flat_map(|fragment| &fragment.placements)
                .find(|placement| &placement.placement_id == placement_id)
                .ok_or("Face contribution placement is absent from the current Body Plan")?;
            let back = self
                .scheduler
                .drivers()
                .get(usize::from(operation.node.0))
                .ok_or("Face contribution has no installed Back")?;
            routes.push(InstalledFaceRoute::prepare(
                FaceContributionContext {
                    wake,
                    plan,
                    play,
                    host,
                    partition,
                    node: operation.node,
                    call: operation.call,
                    contract: &operation.contract_id,
                },
                placement,
                back,
            )?);
        }
        self.face_contribution_routes = routes;
        Ok(())
    }
}
