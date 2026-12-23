//! Selected IMAGE result custody. Escaped immutable Fore payload clones retain
//! the shared byte charge; borrowing cannot move other report backing.
use super::*;
use crate::kernel_preparation::ImageMemoryLease;

pub struct ImageBodyRunReport {
    pub(super) report: BodyRunReport,
    pub(super) _memory: ImageMemoryLease,
}
impl ImageBodyRunReport {
    pub fn report(&self) -> &BodyRunReport {
        &self.report
    }
    /// Match the exact content and selected reference after this IMAGE Play's
    /// output commit. The borrowed evidence is not membership or ACK authority.
    #[cfg(target_os = "linux")]
    pub fn recording_commit_matches(
        &self,
        reference: &[u8],
        content: &[u8],
    ) -> Option<conduit_dht11_observation::recording_publication::RecordedRange> {
        let observer = self.report.recording_observer.as_ref()?;
        (observer.encoded_reference() == reference && observer.committed_content_matches(content))
            .then(|| observer.committed())
            .flatten()
    }
}
impl StdHost {
    /// Direct cooperative tick-only execution. The result retains its byte
    /// charge until this wrapper and any escaped Fore payload clones drop; timer slots
    /// retire independently. No raw-report conversion is supplied.
    pub fn run_selected_image_body_plan_to_with_start<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<(), String>,
    {
        self.run_selected_image_body_plan_with_output_to_with_start(
            request, output, timer, None, started,
        )
    }
    /// Same selected custody, with the ordinary sealed finite Fore output.
    /// The caller adapter's own backing/effects remain independently admitted.
    pub fn run_selected_image_body_plan_with_output_to_with_start<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        fore: Option<&mut dyn BodyForeOutputAdapter>,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<(), String>,
    {
        self.run_selected_image_body_plan_with_ack_to(
            request,
            &[],
            output,
            timer,
            fore,
            started,
            None,
        )
    }
    /// Accept one local request for a selected, prepared Source checker.
    /// Input bytes remain caller-owned. The IMAGE funds the feeder, kernel
    /// values and acknowledged reply before publishing Start.
    pub fn run_selected_image_body_plan_with_committed_startup_to<
        'a,
        W: Write,
        T: TimerAdapter,
        F,
    >(
        &mut self,
        request: BodyRunRequest<'_>,
        inputs: &'a [ExternalForeInput],
        output: &mut W,
        timer: &mut T,
        fore: Option<&'a mut dyn BodyForeOutputAdapter>,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<CommittedBodyStartup, String>,
    {
        self.run_selected_image_body_plan_with_ack_to(
            request, inputs, output, timer, fore, started, None,
        )
    }
    pub fn run_selected_image_body_plan_with_face_to<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        observer: &mut dyn BodyFaceContributionObserver,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<(), String>,
    {
        self.run_selected_image_body_plan_with_output_and_face_to(
            request, output, timer, None, observer, started,
        )
    }

    /// Deliver a sealed output Fore alongside Face contributions in an IMAGE
    /// Play that requires only the ordinary lifecycle acknowledgement.
    pub fn run_selected_image_body_plan_with_output_and_face_to<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        fore: Option<&mut dyn BodyForeOutputAdapter>,
        observer: &mut dyn BodyFaceContributionObserver,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<(), String>,
    {
        self.run_selected_image_body_plan_with_ack_to(
            request,
            &[],
            output,
            timer,
            fore,
            started,
            Some(observer),
        )
    }

    pub fn run_selected_image_body_plan_with_startup_and_face_to<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        observer: &mut dyn BodyFaceContributionObserver,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<CommittedBodyStartup, String>,
    {
        self.run_selected_image_body_plan_with_startup_output_and_face_to(
            request, output, timer, None, observer, started,
        )
    }

    /// Deliver an admitted output Fore alongside ordinary Face contributions
    /// while retaining the same IMAGE and startup acknowledgement custody.
    pub fn run_selected_image_body_plan_with_startup_output_and_face_to<
        W: Write,
        T: TimerAdapter,
        F,
    >(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        fore: Option<&mut dyn BodyForeOutputAdapter>,
        observer: &mut dyn BodyFaceContributionObserver,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<CommittedBodyStartup, String>,
    {
        self.run_selected_image_body_plan_with_ack_to(
            request,
            &[],
            output,
            timer,
            fore,
            started,
            Some(observer),
        )
    }

    /// Run the local resident interaction Fore and ordinary Face contributions
    /// in the same funded Body Play. The owner receiver and queue are selected
    /// before the kernel starts, and neither grants a Mask route.
    pub fn run_selected_image_body_plan_with_patchbay_to<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        live: WaitingPatchbayFore<'_>,
        output: &mut W,
        timer: &mut T,
        observer: &mut dyn BodyFaceContributionObserver,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<BodyStartedAcknowledgment, String>,
    {
        self.run_selected_image_body_plan_with_live_input(
            request,
            &[live.queue],
            live.output,
            output,
            timer,
            observer,
            started,
        )
    }

    /// Attach the exact resident Chat input to a funded Play that publishes
    /// through the owner Face observer. Input and publication share one Plan.
    pub fn run_selected_image_body_plan_with_resident_chat_to<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        queue: &BodyLiveForeQueue,
        output: &mut W,
        timer: &mut T,
        observer: &mut dyn BodyFaceContributionObserver,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<BodyStartedAcknowledgment, String>,
    {
        if !queue.is_resident_chat_input() {
            return Err("resident Chat execution requires its exact selected input queue".into());
        }
        struct NoExternalOutput;
        impl BodyForeOutputAdapter for NoExternalOutput {
            fn deliver(&mut self, _: &ExternalForeDelivery) -> Result<(), String> {
                Err("resident Chat publishes only through its Face observer".into())
            }
        }
        self.run_selected_image_body_plan_with_live_input(
            request,
            &[queue],
            &mut NoExternalOutput,
            output,
            timer,
            observer,
            started,
        )
    }

    /// Attach the complete set of owner-selected local input queues to one
    /// funded Body Play. Each queue must match one sealed input of its Plot.
    #[allow(clippy::too_many_arguments)]
    pub fn run_selected_image_body_plan_with_live_input<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        queues: &[&BodyLiveForeQueue],
        receiver: &mut dyn BodyForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        observer: &mut dyn BodyFaceContributionObserver,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<BodyStartedAcknowledgment, String>,
    {
        if queues.is_empty() {
            return Err("selected live input requires at least one queue".into());
        }
        if !self.kernel_resources.has_image_bounds() {
            let _live_guard = LiveForeTerminalGuard(queues);
            return Err("selected live input requires IMAGE-bound Host".into());
        }
        let context = if queues.iter().any(|queue| queue.is_resident_chat_input()) {
            let Some(context) = self.body_conversation_context_source() else {
                let _live_guard = LiveForeTerminalGuard(queues);
                return Err("resident Chat requires a current context source".into());
            };
            Some(context)
        } else {
            None
        };
        let mut started = started;
        let acknowledge = |play: &BodyPlayIdentity, wake: &Wake| {
            let receipt = started(play, wake)?;
            if let Some(source) = &context {
                source.acknowledge_started(play, wake)?;
            }
            Ok::<_, String>(receipt)
        };
        let mut custody = None;
        let report = self.run_body_plan_to_with_start_and_clock_and_creche(
            request,
            output,
            timer,
            None,
            None,
            None,
            Some((queues, receiver)),
            None,
            None,
            None,
            acknowledge,
            Some(&mut custody),
            Some(observer),
            None,
        )?;
        Ok(ImageBodyRunReport {
            report,
            _memory: custody.ok_or("selected live input lost its backing custody")?,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn run_selected_image_body_plan_with_ack_to<'a, W: Write, T: TimerAdapter, F, A>(
        &mut self,
        request: BodyRunRequest<'_>,
        inputs: &'a [ExternalForeInput],
        output: &mut W,
        timer: &mut T,
        fore: Option<&'a mut dyn BodyForeOutputAdapter>,
        started: F,
        observer: Option<&mut dyn BodyFaceContributionObserver>,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<A, String>,
        A: StartupAcknowledgmentValue,
    {
        if !inputs.is_empty() && fore.is_none() {
            return Err("selected IMAGE input requires an acknowledged output".into());
        }
        if !self.kernel_resources.has_image_bounds() {
            return Err("selected IMAGE execution requires IMAGE-bound Host".into());
        }
        let mut custody = None;
        let report = self.run_body_plan_to_with_start_and_clock_and_creche(
            request,
            output,
            timer,
            None,
            None,
            fore.map(|adapter| (inputs, false, adapter)),
            None,
            None,
            None,
            None,
            started,
            Some(&mut custody),
            observer,
            None,
        )?;
        Ok(ImageBodyRunReport {
            report,
            _memory: custody.ok_or("selected IMAGE result lost its backing custody")?,
        })
    }
}

pub(super) fn prepare_lifecycle(
    request: &BodyRunRequest<'_>,
    play: &BodyPlayIdentity,
    host: &conduit_core::HostAdvertisement,
) -> Result<(Wake, SignIdentity), String> {
    let sign = |sequence| {
        bind_sign(
            &host.host_id,
            &host.boot_id,
            Some(&play.active_play_id),
            sequence,
        )
    };
    let wake = request
        .wake
        .body_plan_ready_borrowed(request.plan, sign(0).sign_id)
        .and_then(|wake| wake.body_play_started_borrowed(request.plan, play, sign(1).sign_id))
        .map_err(|error| format!("Body start lifecycle: {error:?}"))?;
    Ok((wake, sign(2)))
}
