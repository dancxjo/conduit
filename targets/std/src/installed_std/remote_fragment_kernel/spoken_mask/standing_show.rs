//! Bind each accepted Face to the available presentation in one Mask Play.
use crate::installed_std::InstalledScheduler;
use conduit_body::BodyPlayIdentity;
use conduit_core::{ActivePlayIdentity, SignId};
use conduit_face::{Face, FaceRole, ManifestationLifecycle, MaskShow, PlannedMaskPlot};
use conduit_kernel::{
    scheduler::HostCallRequest, BoundedValueRef, Failure, FailureCode, HostCallDisposition,
    HostCallOutcome,
};
use std::io::Cursor;

pub(super) struct ShowProducer {
    plan: std::sync::Arc<PlannedMaskPlot>,
    play: ActivePlayIdentity,
    body_play: BodyPlayIdentity,
    latest_revision: Option<u64>,
    output: Box<[u8]>,
}

impl ShowProducer {
    pub(super) fn prepare(
        plan: std::sync::Arc<PlannedMaskPlot>,
        play: ActivePlayIdentity,
        body_play: BodyPlayIdentity,
    ) -> Result<Self, String> {
        PlannedMaskPlot::admit_flow(&plan.mask, &plan.plan)
            .map_err(|error| format!("validate standing spoken Mask: {error:?}"))?;
        let placement = plan.show_placement();
        if placement.implementation_id.as_str()
            != conduit_std_offers::STANDING_SPOKEN_SHOW_IMPLEMENTATION
            || placement.host_id != play.host_id
            || placement.boot_id != play.boot_id
            || plan.plan.plan_id != play.plan_id
        {
            return Err("standing spoken Show producer differs from the selected placement".into());
        }
        Ok(Self {
            plan,
            play,
            body_play,
            latest_revision: None,
            output: vec![0; conduit_face::MAX_RENDERER_VALUE_BYTES as usize].into_boxed_slice(),
        })
    }

    fn show(&self, face: &Face) -> Result<MaskShow, String> {
        if face.basis.body_id.as_ref() != Some(&self.body_play.body_id)
            || face.basis.wake_id.as_ref() != Some(&self.body_play.wake_id)
            || face
                .basis
                .active_play_id
                .as_ref()
                .is_some_and(|play| play != &self.body_play.active_play_id)
            || self
                .latest_revision
                .is_some_and(|last| face.revision <= last)
        {
            return Err("standing spoken Show requires the next Face of this Body Play".into());
        }
        // The aggregate Body Face has no one producing Plot. Its custody
        // comes from the original protected cohort, bound during preparation.
        let body_subject = format!("body/{}", self.body_play.body_id.as_str());
        let subject = face
            .subjects
            .iter()
            .find(|subject| subject.role == FaceRole::Body && subject.identity == body_subject)
            .ok_or("standing spoken Show requires the Body Subject")?;
        let occurrence = format!("{}/{}", self.play.active_play_id.as_str(), face.revision);
        MaskShow::prepared_in_flow(
            &self.plan,
            face,
            self.play.clone(),
            subject.identity.clone(),
            "spoken-mask/current-face".into(),
            SignId::from(format!("sign/{occurrence}/prepared")),
        )
        .and_then(|show| {
            show.transition(
                ManifestationLifecycle::Available,
                SignId::from(format!("sign/{occurrence}/available")),
            )
        })
        .map_err(|error| format!("prepare standing spoken Show: {error:?}"))
    }

    pub(super) fn complete(
        &mut self,
        scheduler: &mut InstalledScheduler,
        request: HostCallRequest,
        maximum: u32,
    ) -> Result<(), String> {
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read standing Face input: {error:?}"))?;
        let result = serde_json::from_slice::<Face>(input)
            .map_err(|error| error.to_string())
            .and_then(|face| self.show(&face).map(|show| (face.revision, show)));
        let outcome = match result {
            Ok((revision, show)) => {
                let capacity = self.output.len().min(maximum as usize);
                let mut writer = Cursor::new(&mut self.output[..capacity]);
                serde_json::to_writer(&mut writer, &show).map_err(|error| {
                    format!("standing Show exceeds its selected output: {error}")
                })?;
                let length = writer.position() as usize;
                let value = scheduler
                    .store_host_value(&self.output[..length])
                    .map_err(|error| format!("store standing Show: {error:?}"))?;
                self.latest_revision = Some(revision);
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(
                        BoundedValueRef::new(value, maximum)
                            .map_err(|error| format!("bound standing Show: {error:?}"))?,
                    ),
                    failure: None,
                }
            }
            Err(_) => HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(Failure {
                    code: FailureCode::InvalidInput,
                    detail: 4115,
                }),
            },
        };
        scheduler
            .complete_host_call(request.node, request.request, outcome)
            .map_err(|error| format!("complete standing Show call: {error:?}"))
    }
}
