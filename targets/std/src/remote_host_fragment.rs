//! host-owned admission for one long-lived remote kernel fragment.
//!
//! The generic remote kernel owns execution and Cord lifecycle. `StdHost`
//! remains the owner of exact capability instances and resource pools, so a
//! remote fragment cannot bypass the same pre-play reservation boundary used
//! by local execution.

use crate::{
    kernel_preparation::KernelResourceReservation, InstalledRemoteFragment, StdHost, TimerAdapter,
};
use conduit_body::{BodyHostTimeAdmission, BodyPlan, BodyPlanTimeAdmission};
use conduit_core::{
    ActivePlayIdentity, BodyTimeQuality, BodyTimeRefusal, BodyTimeRequirement, PlanFragment,
};
use conduit_kernel::scheduler::{HostCallRequest, SchedulerStatus};
use core::ops::{Deref, DerefMut};

mod finite_microphone;
mod funded;
mod funded_clock;

pub struct AdmittedRemoteFragment {
    runtime: InstalledRemoteFragment,
    reservation: Option<KernelResourceReservation>,
    identity: ActivePlayIdentity,
    offer_generation: conduit_core::OfferGeneration,
    body_time: Option<(BodyTimeRequirement, BodyHostTimeAdmission)>,
    clock_quality: Option<BodyTimeQuality>,
    last_clock_sample: Option<conduit_core::MonotonicInstant>,
    funded_clock: Option<funded_clock::FundedRemoteClock>,
    finite_microphone: Option<Box<finite_microphone::RemoteFiniteMicrophone>>,
    _image_memory: Option<[crate::kernel_preparation::ImageMemoryLease; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum RemoteBodyTimeStepRefusal {
    NotQualified,
    Quality(BodyTimeQuality),
    Readiness(BodyTimeRefusal),
    Kernel(String),
}

impl AdmittedRemoteFragment {
    pub fn runtime(&self) -> &InstalledRemoteFragment {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut InstalledRemoteFragment {
        &mut self.runtime
    }

    pub fn identity(&self) -> &ActivePlayIdentity {
        &self.identity
    }

    pub fn bind_direct_spoken_mask(
        &mut self,
        prepared: crate::direct_spoken_mask_runtime::DirectSpokenMaskPreparation,
    ) -> Result<(), String> {
        self.runtime
            .bind_direct_spoken_mask(&self.identity, prepared)
    }

    pub fn bind_standing_spoken_mask(
        &mut self,
        planned: std::sync::Arc<conduit_face::PlannedMaskPlot>,
        body_play: conduit_body::BodyPlayIdentity,
    ) -> Result<(), String> {
        self.runtime
            .bind_standing_spoken_mask(&self.identity, planned, body_play)
    }

    pub fn bind_generative_spoken_mask(
        &mut self,
        prepared: crate::spoken_mask_runtime::SpokenMaskPreparation,
    ) -> Result<(), String> {
        self.runtime
            .bind_generative_spoken_mask(&self.identity, prepared)
    }

    pub fn clock_quality(&self) -> Option<&BodyTimeQuality> {
        self.clock_quality.as_ref()
    }

    pub fn step(&mut self) -> Result<SchedulerStatus, String> {
        self.runtime.step()
    }

    #[allow(clippy::result_large_err)]
    pub fn step_with_body_time<T: TimerAdapter>(
        &mut self,
        timer: &mut T,
    ) -> Result<SchedulerStatus, RemoteBodyTimeStepRefusal> {
        self.check_body_time(timer)?;
        self.runtime
            .step_body_time_admitted()
            .map_err(RemoteBodyTimeStepRefusal::Kernel)
    }

    pub(crate) fn matches_current_host(&self, host: &conduit_core::HostAdvertisement) -> bool {
        self.identity.host_id == host.host_id
            && self.identity.boot_id == host.boot_id
            && self.offer_generation == host.offer_generation
    }

    #[allow(clippy::result_large_err)]
    pub(crate) fn check_body_time(
        &mut self,
        timer: &mut impl TimerAdapter,
    ) -> Result<(), RemoteBodyTimeStepRefusal> {
        if let Some(clock) = &mut self.funded_clock {
            clock
                .advance(timer)
                .map_err(RemoteBodyTimeStepRefusal::Readiness)?;
            return Ok(());
        }
        let (requirement, admission) = self
            .body_time
            .as_ref()
            .ok_or(RemoteBodyTimeStepRefusal::NotQualified)?;
        if let Some(quality) = self.clock_quality.as_ref() {
            if !matches!(quality, BodyTimeQuality::Ready { .. }) {
                return Err(RemoteBodyTimeStepRefusal::Quality(quality.clone()));
            }
        }
        let quality = match timer.monotonic_observation(admission.host_id(), admission.boot_id()) {
            Some(sample) => {
                if self
                    .last_clock_sample
                    .as_ref()
                    .is_some_and(|previous| previous.clock() != sample.clock())
                {
                    BodyTimeQuality::Unsupported {
                        reason: BodyTimeRefusal::DifferentClock,
                    }
                } else if self
                    .last_clock_sample
                    .as_ref()
                    .is_some_and(|previous| sample.ticks() < previous.ticks())
                {
                    BodyTimeQuality::Unsupported {
                        reason: BodyTimeRefusal::Regressed,
                    }
                } else {
                    let (transport, scheduler) = admission.execution_bounds();
                    let quality = requirement.assess_with_execution_bounds(
                        admission.correlation(),
                        &sample,
                        transport,
                        scheduler,
                    );
                    if matches!(quality, BodyTimeQuality::Ready { .. }) {
                        self.last_clock_sample = Some(sample);
                    }
                    quality
                }
            }
            None => BodyTimeQuality::Unsupported {
                reason: BodyTimeRefusal::Unavailable,
            },
        };
        self.clock_quality = Some(quality.clone());
        if !matches!(quality, BodyTimeQuality::Ready { .. }) {
            return Err(RemoteBodyTimeStepRefusal::Quality(quality));
        }
        Ok(())
    }
}

impl Deref for AdmittedRemoteFragment {
    type Target = InstalledRemoteFragment;

    fn deref(&self) -> &Self::Target {
        &self.runtime
    }
}

impl DerefMut for AdmittedRemoteFragment {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.runtime
    }
}

impl StdHost {
    pub fn prepare_remote_fragment_with_body_time<T: TimerAdapter>(
        &mut self,
        plan: &BodyPlan,
        admission: &BodyPlanTimeAdmission,
        fragment: &PlanFragment,
        timer: &mut T,
    ) -> Result<AdmittedRemoteFragment, String> {
        plan.verify_seal()
            .map_err(|error| format!("Body Plan validation: {error:?}"))?;
        if admission.plan_id() != &plan.plan_id {
            return Err("BodyTime admission belongs to a different Body Plan".into());
        }
        if !plan
            .plots
            .iter()
            .any(|plot| plot.plan.fragments.contains(fragment))
            && !plan.mask_topologies.iter().any(|topology| {
                topology
                    .chains
                    .iter()
                    .any(|chain| chain.plan.fragments.contains(fragment))
            })
        {
            return Err("remote fragment is not in the admitted Body Plan".into());
        }
        let requirement = plan
            .body_time_requirement
            .as_ref()
            .ok_or_else(|| "remote Body Plan has no BodyTime requirement".to_string())?;
        let local = admission
            .for_host(&self.advertisement.host_id, &self.advertisement.boot_id)
            .ok_or_else(|| "BodyTime admission does not include this Host/Boot".to_string())?;
        let sample = timer
            .monotonic_observation(&self.advertisement.host_id, &self.advertisement.boot_id)
            .ok_or_else(|| "remote BodyTime fragment has no local clock".to_string())?;
        let (transport, scheduler) = local.execution_bounds();
        match requirement.assess_with_execution_bounds(
            local.correlation(),
            &sample,
            transport,
            scheduler,
        ) {
            quality @ BodyTimeQuality::Ready { .. } => {
                let mut prepared = self.prepare_remote_fragment(fragment)?;
                prepared.runtime.require_body_time();
                prepared.body_time = Some((requirement.clone(), local.clone()));
                prepared.clock_quality = Some(quality);
                prepared.last_clock_sample = Some(sample);
                Ok(prepared)
            }
            quality => Err(format!("remote BodyTime fragment quality: {quality:?}")),
        }
    }

    pub fn poll_remote_body_conversation_context(
        &self,
        fragment: &mut AdmittedRemoteFragment,
    ) -> Result<bool, String> {
        fragment
            .runtime
            .poll_body_conversation_context(self.body_conversation_context.as_ref())
    }

    /// Complete only the existing microphone operation using this Host's selected adapter.
    pub fn complete_remote_microphone_host_call(
        &mut self,
        fragment: &mut AdmittedRemoteFragment,
        request: HostCallRequest,
        cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        let advertisement = self.advertisement();
        if fragment.identity.host_id != advertisement.host_id
            || fragment.identity.boot_id != advertisement.boot_id
            || fragment.offer_generation != advertisement.offer_generation
        {
            return Err(
                "remote microphone fragment belongs to another Host, Boot, or offer generation"
                    .into(),
            );
        }
        if finite_microphone::is_pcm_pull(
            fragment
                .runtime
                .host_request_view(request)?
                .contract_id
                .as_str(),
        ) {
            return self.stage_remote_finite_microphone(fragment, request, cancelled);
        }
        fragment.runtime.complete_microphone_provider_host_call(
            request,
            self.microphone.as_mut(),
            cancelled,
        )
    }

    pub fn complete_remote_voice_host_call<F>(
        &mut self,
        fragment: &mut AdmittedRemoteFragment,
        request: HostCallRequest,
        cancelled: F,
    ) -> Result<bool, String>
    where
        F: Fn() -> bool + Copy,
    {
        fragment.runtime.complete_voice_provider_host_call(
            request,
            self.speech_recognition.as_mut(),
            self.local_model.as_deref_mut(),
            cancelled,
        )
    }

    pub fn complete_remote_vision_host_call(
        &mut self,
        fragment: &mut AdmittedRemoteFragment,
        request: HostCallRequest,
        observed_at_micros: u64,
    ) -> Result<bool, String> {
        fragment.runtime.complete_vision_host_call(
            request,
            self.vision.as_mut(),
            observed_at_micros,
        )
    }

    pub fn prepare_remote_fragment(
        &mut self,
        fragment: &PlanFragment,
    ) -> Result<AdmittedRemoteFragment, String> {
        let advertisement = self.advertisement().clone();
        let reservation = self
            .kernel_resources
            .prepare_and_reserve(&advertisement, fragment)?;
        let play = match self.issue_kernel_play(fragment) {
            Ok(play) => play,
            Err(error) => {
                self.kernel_resources.release(reservation)?;
                return Err(error);
            }
        };
        let mut runtime = match InstalledRemoteFragment::prepare(
            &advertisement,
            fragment,
            play.identity().play_sequence,
        ) {
            Ok(runtime) => runtime,
            Err(error) => {
                self.kernel_resources.release(reservation)?;
                return Err(error);
            }
        };
        if let Err(error) = runtime.attach_member_playback(fragment, self.playback.as_ref()) {
            self.kernel_resources.release(reservation)?;
            return Err(error);
        }
        let finite_microphone =
            match self.prepare_remote_finite_microphone(fragment, play.identity()) {
                Ok(prepared) => prepared,
                Err(error) => {
                    self.kernel_resources.release(reservation)?;
                    return Err(error);
                }
            };
        Ok(AdmittedRemoteFragment {
            runtime,
            finite_microphone,
            reservation: Some(reservation),
            identity: play.identity().clone(),
            offer_generation: advertisement.offer_generation,
            body_time: None,
            clock_quality: None,
            last_clock_sample: None,
            funded_clock: None,
            _image_memory: None,
        })
    }

    /// Consume the admitted receiver and release its reservation. Descriptive
    /// request copies cannot keep this receiver alive. This ownership property
    /// does not establish hostile worker termination or async callback fencing.
    ///
    /// The receiver remains usable before release:
    ///
    /// ```no_run
    /// use conduit_std_host::{AdmittedRemoteFragment, StdHost};
    /// fn before_release(host: &mut StdHost, mut old: AdmittedRemoteFragment) {
    ///     let _ = old.next_host_request();
    ///     host.release_remote_fragment(old).unwrap();
    /// }
    /// ```
    ///
    /// ```compile_fail,E0382
    /// use conduit_std_host::{AdmittedRemoteFragment, StdHost};
    /// fn old_receiver(host: &mut StdHost, mut old: AdmittedRemoteFragment) {
    ///     host.release_remote_fragment(old).unwrap();
    ///     old.next_host_request(); // the released owner has been consumed
    /// }
    /// ```
    pub fn release_remote_fragment(
        &mut self,
        mut fragment: AdmittedRemoteFragment,
    ) -> Result<(), String> {
        self.release_retained_remote_fragment(&mut fragment)
    }

    pub(crate) fn release_retained_remote_fragment(
        &mut self,
        fragment: &mut AdmittedRemoteFragment,
    ) -> Result<(), String> {
        if fragment.runtime.native_clock_retiring()? {
            return Err("member clock provider is still settling cancellation".into());
        }
        if fragment.runtime.has_native_clock() && self.native_source.is_some() {
            return Err("member clock owner has an occupied Host slot".into());
        }
        if let Some(owner) = fragment.runtime.restore_native_clock()? {
            self.native_source = Some(owner);
        }
        fragment.retire_finite_microphone()?;
        fragment.runtime.retire_member_playback()?;
        fragment.runtime.retire_speech_streams();
        fragment.runtime.retire_speech_commit();
        fragment.runtime.retire_spoken_artifacts();
        let reservation = fragment
            .reservation
            .as_ref()
            .ok_or_else(|| "remote fragment reservation was already released".to_string())?;
        self.kernel_resources.release_borrowed(reservation)?;
        fragment
            .runtime
            .cancel_member_model_stream(self.local_model.as_deref_mut());
        fragment.reservation.take();
        Ok(())
    }
}
