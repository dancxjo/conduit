//! Correlate admitted Face projectors with the scheduler's actual installed Backs.
use super::*;
use crate::body_execution::face_contribution::FaceContributionContext;
use crate::installed_std::face_contribution_route::InstalledFaceRoute;
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};
use conduit_std_offers::AmbientFaceProjection;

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

fn is_ambient_call(operation: &LoweredHostCall) -> bool {
    [
        AmbientFaceProjection::Home,
        AmbientFaceProjection::Clock,
        AmbientFaceProjection::Wallpaper,
    ]
    .into_iter()
    .any(|projection| {
        let (project, custody) = projection.calls();
        (match operation.call.0 {
            0 => operation.contract_id.as_str() == project,
            1 => operation.contract_id.as_str() == custody,
            _ => false,
        }) && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == projection.kind())
            && operation.maximum_in_flight == 1
            && operation.binding.maximum_input_bytes == projection.input_bytes()
            && operation.binding.maximum_output_bytes == 0
    })
}

pub(super) fn is_face_contribution_call(operation: &LoweredHostCall) -> bool {
    if is_ambient_call(operation) {
        return true;
    }
    let contracts = [
        (
            conduit_chat::RESIDENT_CHAT_FACE_PUBLICATION_KIND,
            conduit_std_offers::RESIDENT_CHAT_PROJECT_CALL,
            conduit_std_offers::RESIDENT_CHAT_CUSTODY_CALL,
        ),
        (
            conduit_semantic_catalog::QUANTITY_OBSERVATION_FACE_KIND,
            conduit_std_offers::QUANTITY_OBSERVATION_PROJECT_CALL,
            conduit_std_offers::QUANTITY_OBSERVATION_CUSTODY_CALL,
        ),
        (
            conduit_semantic_catalog::REPORTED_GENERATION_FACE_KIND,
            conduit_std_offers::REPORTED_GENERATION_PROJECT_CALL,
            conduit_std_offers::REPORTED_GENERATION_CUSTODY_CALL,
        ),
        (
            conduit_semantic_catalog::REPORTED_GENERATION_PAIR_FACE_KIND,
            conduit_std_offers::REPORTED_GENERATION_PAIR_PROJECT_CALL,
            conduit_std_offers::REPORTED_GENERATION_PAIR_CUSTODY_CALL,
        ),
    ];
    // Factories validate the complete exact offers before Play. Classification
    // never reconstructs a schema or admits another operation.
    contracts.into_iter().any(|(kind, project, custody)| {
        let expected = match operation.call.0 {
            0 => project,
            1 => custody,
            _ => return false,
        };
        operation.contract_id.as_str() == expected
            && operation
                .target_kind
                .as_ref()
                .is_some_and(|target| target.as_str() == kind)
            && operation.maximum_in_flight == 1
            && operation.binding.maximum_output_bytes == 0
    })
}
