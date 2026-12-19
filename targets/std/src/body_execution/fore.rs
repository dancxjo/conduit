//! Typed finite and live Fore entrances share the ordinary Body runner.
use super::*;

/// Owner of the exact selected Chat Fore receipt. Accepted completion
/// retires the original action after the kernel takes output custody.
pub trait ChatInteractionHost {
    /// Copy the original admitted UTF-8 into the kernel's bounded scratch.
    /// Shared owner custody may release its lock as soon as this returns.
    fn copy_admitted_message(
        &self,
        delivered: &[u8],
        output: &mut [u8],
    ) -> Result<usize, conduit_chat::ChatSubmissionRefusal>;

    fn complete_submission(&mut self, request: HostCallRequest) -> Result<(), String>;
}

pub(super) fn validate_funded_receiver(
    plan: &BodyPlan,
    local_host: &conduit_core::HostId,
    adapter: &mut dyn BodyForeOutputAdapter,
) -> Result<(), String> {
    let local_calls = plan
        .plots
        .iter()
        .flat_map(|resident| &resident.plan.fragments)
        .filter(|fragment| &fragment.host_id == local_host)
        .flat_map(|fragment| &fragment.placements)
        .flat_map(|placement| &placement.host_calls);
    let selects = |contract: &str| {
        local_calls
            .clone()
            .any(|call| call.contract_id.as_str() == contract)
    };
    if selects(conduit_std_offers::PATCHBAY_INTERACTION_OPERATION)
        && adapter.patchbay_interaction_host().is_none()
    {
        return Err("funded live Fore requires an admitted Patchbay owner receiver".into());
    }
    if selects(conduit_chat::CHAT_SUBMIT_HOST_CALL) && adapter.chat_interaction_host().is_none() {
        return Err("funded Chat Fore requires its admitted owner receiver".into());
    }
    Ok(())
}

impl StdHost {
    /// Execute a sealed local Body with caller-supplied, typed Fore values and
    /// an acknowledging output adapter. The exact scoped, finite preloaded
    /// Todo scan is admitted; later Mask actions and other activation routes
    /// remain unavailable.
    pub fn run_body_plan_with_fore_to<W: Write, T: TimerAdapter>(
        &mut self,
        request: BodyRunRequest<'_>,
        inputs: &[ExternalForeInput],
        sequential: bool,
        fore_output: &mut dyn BodyForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
    ) -> Result<BodyRunReport, String> {
        self.run_body_plan_with_fore_to_with_start(
            request,
            inputs,
            sequential,
            fore_output,
            output,
            timer,
            |_, _| Ok(()),
        )
    }

    /// Run one retained Body Play while an admitted typed queue receives
    /// later values. Face/Mask action routing is a separate semantic boundary;
    /// the queue must be closed explicitly to complete.
    pub fn run_body_plan_with_live_fore_to<W: Write, T: TimerAdapter>(
        &mut self,
        request: BodyRunRequest<'_>,
        queue: &BodyLiveForeQueue,
        fore_output: &mut dyn BodyForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
    ) -> Result<BodyRunReport, String> {
        self.run_body_plan_with_live_fore_to_with_start(
            request,
            queue,
            fore_output,
            output,
            timer,
            |_, _| Ok(()),
        )
    }

    /// Publish the admitted live Play before waiting for later typed actions.
    pub fn run_body_plan_with_live_fore_to_with_start<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        queue: &BodyLiveForeQueue,
        fore_output: &mut dyn BodyForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        started: F,
    ) -> Result<BodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<(), String>,
    {
        self.run_body_plan_to_with_start_and_clock(
            request,
            output,
            timer,
            None,
            None,
            None,
            Some((queue, fore_output)),
            None,
            None,
            started,
        )
    }

    /// Publish the exact admitted Play before the kernel advances. A caller may
    /// durably retain the start and refuse execution if that publication fails.
    /// The callback is never invoked for preparation or reservation refusal.
    #[allow(clippy::too_many_arguments)]
    pub fn run_body_plan_with_fore_to_with_start<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        inputs: &[ExternalForeInput],
        sequential: bool,
        fore_output: &mut dyn BodyForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        started: F,
    ) -> Result<BodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<(), String>,
    {
        self.run_body_plan_to_with_start_and_clock(
            request,
            output,
            timer,
            None,
            None,
            Some((inputs, sequential, fore_output)),
            None,
            None,
            None,
            started,
        )
    }
}
