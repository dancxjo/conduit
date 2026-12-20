//! One installed owner's pending Patchbay command and bounded worker receipt.
use conduit_face::{Face, FaceContributionBasis, FaceInteraction, MaskShow};
use conduit_kernel::{Failure, FailureCode, HostCallDisposition, HostCallOutcome};
use conduit_std_host::{
    body_execution::{BodyForeOutputAdapter, PatchbayInteractionHost},
    BodyLiveForeAdmission, BodyLiveForeQueue, ExternalForeDelivery,
};
use patchbay_application::{
    patchbay_interaction_outcome, PatchbayApplicationPort, PatchbayApplicationRequest,
    PatchbayCommandRefusal, PreparedPatchbayCommand,
};
use std::sync::{Arc, Mutex};

pub(super) type PatchbayResult = Result<Option<PatchbayApplicationRequest>, PatchbayCommandRefusal>;

#[derive(Clone)]
pub(in super::super) struct PreparedPatchbay {
    pub(super) queue: BodyLiveForeQueue,
    pub(super) receiver: PatchbayReceiver,
    basis: FaceContributionBasis,
    fragment: conduit_core::FragmentId,
    plan: conduit_core::PlanId,
}

pub(in super::super) fn prepare(
    host: &conduit_std_host::StdHost,
    plan: &conduit_body::BodyPlan,
    sources: &[super::super::super::retained_source::RetainedPlotSource],
    control: conduit_std_host::RunControl,
    select_play: impl FnOnce() -> Result<conduit_body::BodyPlayIdentity, String>,
) -> Result<Option<PreparedPatchbay>, String> {
    let mut owners = plan.plots.iter().flat_map(|part| {
        part.plan.fragments.iter().flat_map(move |fragment| {
            fragment.placements.iter().filter_map(move |gear| {
                (gear.kind_id.as_str() == patchbay_application::PATCHBAY_INTERACTION_KIND)
                    .then_some((part, fragment, gear))
            })
        })
    });
    let Some((part, fragment, gear)) = owners.next() else {
        return Ok(None);
    };
    if owners.next().is_some() || host.image_identity().is_none() {
        return Err("Patchbay requires one resident owner on an IMAGE-bound Host".into());
    }
    let current = host.advertisement();
    if fragment.host_id != current.host_id
        || fragment.boot_id != current.boot_id
        || fragment.offer_generation != current.offer_generation
    {
        return Err("Patchbay Fore requires the current owner Host fragment".into());
    }
    let play = select_play()?;
    if play != conduit_body::BodyPlayIdentity::bind(plan, play.play_sequence) {
        return Err("Patchbay Play differs from the retained Body Plan".into());
    }
    let subjects = plan
        .plots
        .iter()
        .map(|part| {
            let plot = sources
                .iter()
                .map(|source| &source.plot.expanded)
                .find(|plot| {
                    plot.checked_plot_id == part.plot.checked_plot_id
                        && plot.source_document_id == part.plot.source_document_id
                })
                .ok_or("Patchbay resident Source is unavailable")?;
            Ok((plot, plot.name.as_str()))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let port = PatchbayApplicationPort::open_body_residents(
        plan,
        &play.active_play_id,
        subjects.into_iter(),
        part.plot.checked_plot_id.as_str(),
    )?;
    let queue =
        BodyLiveForeQueue::for_face_interaction_plan(&part.plan, &gear.placement_id, control, 256)?;
    Ok(Some(PreparedPatchbay {
        queue,
        fragment: fragment.fragment_id.clone(),
        plan: part.plan.plan_id.clone(),
        receiver: PatchbayReceiver::new(port),
        basis: FaceContributionBasis {
            checked_plot_id: part.plot.checked_plot_id.clone(),
            plan_id: play.plan_id,
            active_play_id: play.active_play_id,
            required_interaction_context: None,
        },
    }))
}

impl PreparedPatchbay {
    pub(in super::super) fn input_for(
        &mut self,
        receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
    ) -> Option<(usize, &BodyLiveForeQueue, &mut dyn PatchbayInteractionHost)> {
        if receipt.global_play.active_play_id != self.basis.active_play_id {
            return None;
        }
        let index = receipt
            .fragments
            .iter()
            .position(|part| part.fragment_id == self.fragment && part.play.plan_id == self.plan)?;
        Some((index, &self.queue, &mut self.receiver))
    }

    pub(in super::super) fn mark_started(&self) {
        self.queue.mark_play_started();
    }

    pub(in super::super) fn mark_terminal(&self) {
        self.queue.mark_play_terminal();
    }

    pub(in super::super) fn matches_plot(&self, plot: &conduit_core::CheckedPlotId) -> bool {
        self.basis.checked_plot_id == *plot && !self.queue.status().play_terminal
    }

    pub(in super::super) fn apply(
        &self,
        face: Face,
        show: &MaskShow,
        interaction: &FaceInteraction,
        deadline: std::time::Instant,
    ) -> Result<Option<PatchbayApplicationRequest>, String> {
        self.submit(face, show, interaction)?;
        loop {
            if let Some(result) = self.take_result()? {
                return Ok(result);
            }
            if self.queue.status().play_terminal || std::time::Instant::now() >= deadline {
                return Err("control-outcome-unknown".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    pub(in super::super) fn submit(
        &self,
        face: Face,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<(), String> {
        if self.receiver.submit(
            &self.queue,
            face,
            show.clone(),
            self.basis.clone(),
            interaction,
        )? == BodyLiveForeAdmission::Full
        {
            return Err("Patchbay interaction Fore is full".into());
        }
        Ok(())
    }

    pub(in super::super) fn take_result(
        &self,
    ) -> Result<Option<Option<PatchbayApplicationRequest>>, String> {
        self.receiver
            .take_result()?
            .map(|result| result.map_err(|error| format!("Patchbay action refused: {error:?}")))
            .transpose()
    }

    pub(in super::super) fn matches_play(&self, play: &conduit_core::ActivePlayId) -> bool {
        self.basis.active_play_id == *play
    }

    pub(in super::super) fn fragment(
        &self,
        body: &conduit_body::BodyId,
        play: Option<&conduit_core::ActivePlayId>,
        focused: bool,
    ) -> Result<Option<conduit_face::FaceFragment>, String> {
        let status = self.queue.status();
        if play != Some(&self.basis.active_play_id) || status.play_terminal {
            return Ok(None);
        }
        let state = self
            .receiver
            .0
            .lock()
            .map_err(|_| "Patchbay receiver unavailable")?;
        state
            .port
            .face_fragment(
                self.basis.clone(),
                body,
                focused
                    && !status.close_requested
                    && state.pending.is_none()
                    && state.result.is_none(),
            )
            .map(Some)
            .map_err(|error| format!("Patchbay Face projection: {error:?}"))
    }
}

#[derive(Clone)]
pub(super) struct PatchbayReceiver(Arc<Mutex<ReceiverState>>);

struct ReceiverState {
    port: PatchbayApplicationPort,
    bytes: Vec<u8>,
    pending: Option<Pending>,
    result: Option<PatchbayResult>,
}

struct Pending {
    face: Face,
    show: MaskShow,
    basis: FaceContributionBasis,
    command: PreparedPatchbayCommand,
}

impl PatchbayReceiver {
    pub(super) fn new(port: PatchbayApplicationPort) -> Self {
        Self(Arc::new(Mutex::new(ReceiverState {
            port,
            bytes: Vec::with_capacity(conduit_face::MAX_FACE_INTERACTION_BYTES),
            pending: None,
            result: None,
        })))
    }

    pub(super) fn submit(
        &self,
        queue: &BodyLiveForeQueue,
        face: Face,
        show: MaskShow,
        basis: FaceContributionBasis,
        interaction: &FaceInteraction,
    ) -> Result<BodyLiveForeAdmission, String> {
        let mut state = self.0.lock().map_err(|_| "Patchbay receiver unavailable")?;
        if state.pending.is_some() || state.result.is_some() {
            return Err("Patchbay action is awaiting its owner receipt".into());
        }
        let body = face
            .basis
            .body_id
            .as_ref()
            .ok_or("Patchbay Face has no Body")?;
        let command = state
            .port
            .admit_face_command(body, basis.clone(), &face, &show, interaction)
            .map_err(|error| format!("Patchbay action refused: {error:?}"))?;
        let bytes = interaction.encode();
        let admission = queue.submit(&bytes)?;
        if let BodyLiveForeAdmission::Accepted { .. } = admission {
            state.bytes.clear();
            state.bytes.extend_from_slice(&bytes);
            state.pending = Some(Pending {
                face,
                show,
                basis,
                command,
            });
        }
        Ok(admission)
    }

    pub(super) fn take_result(&self) -> Result<Option<PatchbayResult>, String> {
        Ok(self
            .0
            .lock()
            .map_err(|_| "Patchbay receiver unavailable")?
            .result
            .take())
    }
}

impl BodyForeOutputAdapter for PatchbayReceiver {
    fn deliver(&mut self, _: &ExternalForeDelivery) -> Result<(), String> {
        Err("Patchbay interaction Fore declares no output".into())
    }

    fn patchbay_interaction_host(&mut self) -> Option<&mut dyn PatchbayInteractionHost> {
        Some(self)
    }
}

impl PatchbayInteractionHost for PatchbayReceiver {
    fn apply_interaction(&mut self, input: &[u8]) -> HostCallOutcome {
        let Ok(mut state) = self.0.lock() else {
            return unavailable();
        };
        if state.bytes != input {
            return unavailable();
        }
        let Some(pending) = state.pending.take() else {
            return unavailable();
        };
        let Some(body) = &pending.face.basis.body_id else {
            return unavailable();
        };
        let result = state.port.execute_face_command(
            pending.command,
            body,
            &pending.basis,
            &pending.face,
            &pending.show,
        );
        let outcome = patchbay_interaction_outcome(&result);
        state.result = Some(result);
        outcome
    }
}

impl super::Owner {
    pub(crate) fn apply_runtime_patchbay_action(
        &mut self,
        show: &conduit_face::MaskShow,
        interaction: &conduit_face::FaceInteraction,
        deadline: std::time::Instant,
    ) -> Result<serde_json::Value, String> {
        let face = self.local_face_snapshot()?;
        if !self.patchbay_inspection {
            return Err("Patchbay inspection is not current".into());
        }
        let request = self
            .runtime_patchbay
            .as_ref()
            .ok_or("Patchbay has no current Play")?
            .apply(face, show, interaction, deadline)?;
        self.finish_runtime_patchbay_action(show, interaction, request)
    }

    pub(crate) fn stage_runtime_patchbay_action(
        &mut self,
        show: &conduit_face::MaskShow,
        interaction: &conduit_face::FaceInteraction,
    ) -> Result<conduit_core::ActivePlayId, String> {
        let face = self.local_face_snapshot()?;
        if !self.patchbay_inspection {
            return Err("Patchbay inspection is not current".into());
        }
        let play = self
            .current_play_id()
            .cloned()
            .ok_or("Patchbay has no current Play")?;
        self.runtime_patchbay
            .as_ref()
            .filter(|patchbay| patchbay.matches_play(&play))
            .ok_or("Patchbay has no receiver for the current Play")?
            .submit(face, show, interaction)?;
        Ok(play)
    }

    pub(crate) fn take_runtime_patchbay_action(
        &mut self,
        play: &conduit_core::ActivePlayId,
        show: &conduit_face::MaskShow,
        interaction: &conduit_face::FaceInteraction,
    ) -> Result<Option<serde_json::Value>, String> {
        let request = self
            .runtime_patchbay
            .as_ref()
            .filter(|patchbay| patchbay.matches_play(play))
            .ok_or("control-outcome-unknown")?
            .take_result()?;
        request
            .map(|request| self.finish_runtime_patchbay_action(show, interaction, request))
            .transpose()
    }

    fn finish_runtime_patchbay_action(
        &mut self,
        show: &conduit_face::MaskShow,
        interaction: &conduit_face::FaceInteraction,
        request: Option<patchbay_application::PatchbayApplicationRequest>,
    ) -> Result<serde_json::Value, String> {
        self.advance_runtime_face_revision()?;
        let request = request.map(|request| match request {
            patchbay_application::PatchbayApplicationRequest::EditCurrent { expanded_plot_id, subject_identity } =>
                serde_json::json!({"kind": "edit-current", "plot_id": expanded_plot_id, "subject": subject_identity}),
            patchbay_application::PatchbayApplicationRequest::ChangeMasks { body_plan_id, mode } =>
                serde_json::json!({"kind": "change-masks", "body_plan_id": body_plan_id, "mode": format!("{mode:?}")}),
        });
        Ok(serde_json::json!({
            "schema": "conduit.patchbay/installed-action@1",
            "interaction_id": interaction.identity.as_str(),
            "prior_show_id": show.show_id,
            "active_play_id": self.current_play_id(),
            "request": request,
        }))
    }
}

fn unavailable() -> HostCallOutcome {
    HostCallOutcome {
        disposition: HostCallDisposition::Denied,
        output: None,
        failure: Some(Failure {
            code: FailureCode::HostCallDenied,
            detail: 71,
        }),
    }
}
