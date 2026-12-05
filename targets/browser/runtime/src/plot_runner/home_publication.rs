//! Project the completed local Home observation through its admitted Mask.
use super::{
    body_face_publication::PreparedBodyFace, home_publication_sample::HomeSample, TourSession,
};
use crate::workspace_mask::{BrowserMaskAcknowledgement, BrowserMaskRuntime};
use conduit_body::{Body, BodyBiographyEvidence, BodyFaceSelector, BodyPlan, Wake};
use conduit_core::ActivePlayId;
use conduit_face::{
    BodyFace, FaceContext, FaceContribution, FaceContributionBasis, FaceContributionRole, FaceFocus,
};

pub(super) struct HomePublication {
    body: Body,
    plan: BodyPlan,
    wake: Wake,
    selector: BodyFaceSelector,
    workspace_bytes: usize,
    revision: u64,
    context: HomeContext,
    publication: Option<PreparedBodyFace>,
    projection_lease: Option<crate::patchbay_ingress::PublicationValueLease>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HomeFaceRequest {
    active_play_id: ActivePlayId,
    observation_sequence: u32,
    context: Option<HomeContext>,
    prior_show_id: Option<String>,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
enum HomeContext {
    Workspace,
    Room,
    Inspection,
}

impl HomePublication {
    pub(super) fn prepare(
        plan: &BodyPlan,
        wake: &Wake,
        evidence: Option<&BodyBiographyEvidence>,
        sample: Option<&HomeSample>,
    ) -> Result<Option<Box<Self>>, String> {
        let Some(sample) = sample else {
            return Ok(None);
        };
        let Some(topology) = plan.mask_topologies.iter().find(|topology| {
            topology.face.source_placement_id.as_ref() == Some(sample.placement())
        }) else {
            return Ok(None);
        };
        let evidence = evidence.ok_or("Home Mask requires started Body evidence")?;
        if evidence.body_id != plan.body_id || !evidence.wakes.iter().any(|current| current == wake)
        {
            return Err("Home Mask has no current started Wake".into());
        }
        Ok(Some(Box::new(Self {
            body: evidence.body.clone(),
            plan: plan.clone(),
            wake: wake.clone(),
            selector: topology.face.clone(),
            workspace_bytes: conduit_semantic_catalog::ambient_home_workspace_bytes()? as usize,
            revision: 0,
            context: HomeContext::Workspace,
            publication: None,
            projection_lease: None,
        })))
    }

    pub(super) fn retire(&mut self) -> Result<(), String> {
        let result = self
            .publication
            .take()
            .map(|mut publication| publication.mask.retire())
            .transpose();
        self.projection_lease = None;
        result.map(|_| ())
    }
}

impl TourSession {
    pub(super) fn home_face_prepare(
        &mut self,
        request: HomeFaceRequest,
    ) -> Result<serde_json::Value, String> {
        if self.cancellation.is_some() || request.active_play_id != self.active_play_id {
            return Err("Home Face request belongs to a stale or retiring Play".into());
        }
        let context = self
            .home_publication
            .as_mut()
            .ok_or("Home Face has no admitted Mask")?;
        let requested = match (request.context, request.prior_show_id.as_deref()) {
            (None, None) => context.context,
            (Some(requested), Some(show_id))
                if context.publication.as_ref().is_some_and(|publication| {
                    publication.lease.is_live() && publication.mask.acknowledges_show(show_id)
                }) =>
            {
                requested
            }
            _ => return Err("Home context change requires the current acknowledged Show".into()),
        };
        let sample = self
            .home_sample
            .as_ref()
            .and_then(|sample| sample.completed(request.observation_sequence))
            .ok_or("Home Face request differs from the latest completed observation")?;
        let checked_plot_id = context
            .selector
            .plot
            .as_ref()
            .ok_or("Home Face has no admitted resident")?
            .checked_plot_id
            .clone();
        let budget = self
            .scheduler
            ._prepared_storage
            .publication_value_budget
            .as_ref()
            .ok_or("Home publication has no prepared parent budget")?;
        let revision = context
            .revision
            .checked_add(1)
            .ok_or("Home Face revision exhausted")?;
        context.retire()?;
        let projection_lease = budget.admit(
            &context.plan.plan_id,
            &self.active_play_id,
            context.workspace_bytes,
        )?;
        let model = conduit_semantic_catalog::PreparedAmbientFaces::prepare()
            .map_err(|error| format!("Home Face preparation: {error:?}"))?;
        let contribution = model
            .home_canonical_observation(
                FaceContributionBasis {
                    checked_plot_id: checked_plot_id.clone(),
                    plan_id: context.plan.plan_id.clone(),
                    active_play_id: self.active_play_id.clone(),
                    required_interaction_context: None,
                },
                sample,
            )
            .map_err(|error| format!("Home Face observation: {error:?}"))?;
        let (face_context, role) = match requested {
            HomeContext::Workspace => (
                FaceContext::ResidentPlot(checked_plot_id),
                FaceContributionRole::Foreground,
            ),
            HomeContext::Room => (FaceContext::Overview, FaceContributionRole::Foreground),
            HomeContext::Inspection => (
                FaceContext::Inspection(checked_plot_id),
                FaceContributionRole::Inspection,
            ),
        };
        let face = BodyFace::project(
            &context.body,
            Some(&context.wake),
            revision,
            face_context,
            FaceFocus::Body,
            vec![FaceContribution::from_face(role, contribution)],
        )
        .map_err(|error| format!("Home Face projection: {error:?}"))?
        .face;
        let (mask, effect) = BrowserMaskRuntime::prepare_selected_in_body_plan(
            context.plan.body_id.clone(),
            self.host_id.clone(),
            self.boot_id.clone(),
            face,
            context.wake.clone(),
            context.plan.clone(),
            &context.selector,
            revision,
        )?;
        let lease = budget.admit(
            &context.plan.plan_id,
            &self.active_play_id,
            mask.reserved_value_storage_bytes(),
        )?;
        drop(model);
        let publication = PreparedBodyFace {
            mask,
            effect,
            lease,
        };
        let result = publication.observe(&context.plan.plan_id, &self.active_play_id)?;
        if serde_json::to_vec(&result)
            .map_err(|error| error.to_string())?
            .len()
            > super::abi::OUTPUT_BYTES
        {
            return Err("Home publication exceeds the existing output bound".into());
        }
        context.revision = revision;
        context.context = requested;
        context.publication = Some(publication);
        context.projection_lease = Some(projection_lease);
        Ok(result)
    }

    pub(super) fn home_face_acknowledge(
        &mut self,
        request: BrowserMaskAcknowledgement,
    ) -> Result<serde_json::Value, String> {
        if self.cancellation.is_some() {
            return Err("Home Play is retiring".into());
        }
        let context = self
            .home_publication
            .as_mut()
            .ok_or("Home Face has no admitted Mask")?;
        let publication = context
            .publication
            .as_mut()
            .ok_or("Home Face has no prepared publication")?;
        if !publication.lease.is_live() {
            return Err("Home publication authority retired".into());
        }
        publication.mask.acknowledge(&request)?;
        publication.observe(&context.plan.plan_id, &self.active_play_id)
    }
}
