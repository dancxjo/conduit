//! Local body-wide execution through the installed std kernel.
use crate::{
    hosted_keyboard::HostedKeyboardAdapter, installed_std::body_kernel::BodyKernel,
    BodyLiveForeQueue, BodyLiveForeStatus, ExternalForeDelivery, ExternalForeInput, RunControl,
    StdHost, TimerAdapter,
};
use conduit_body::{BodyPlan, BodyPlanTimeAdmission, BodyPlayIdentity, Wake};
use conduit_core::{
    bind_sign, BodyClockCorrelation, BodyTimeQuality, BodyTimeRefusal, BodyTimeRequirement,
    MonotonicDuration, MonotonicInstant, SignIdentity, TerminalDisposition,
};
use conduit_kernel::{scheduler::HostCallRequest, KernelEvent};
use conduit_plan_lowering::lowering::KernelIdentityMap;
use std::io::Write;
use std::path::Path;

impl StdHost {
    /// The next identity for this exact checked Body proposal. This neither
    /// consumes the sequence nor reserves resources. A caller must retain
    /// exclusive Host custody and recheck before admitting or starting work.
    pub fn prospective_body_play(
        &self,
        wake: &Wake,
        plan: &BodyPlan,
    ) -> Result<BodyPlayIdentity, String> {
        plan.validate_for(wake)
            .map_err(|error| format!("Body Plan validation: {error:?}"))?;
        self.next_kernel_play_sequence
            .checked_add(1)
            .ok_or("Body Play sequence exhausted")?;
        Ok(BodyPlayIdentity::bind(plan, self.next_kernel_play_sequence))
    }
}

mod parsec_instruction_observation;
pub use parsec_instruction_observation::ParsecInputInstructionObservation;
#[path = "body_execution/parsec_instruction_effect_observation.rs"]
mod parsec_instruction_effect_observation;
pub use parsec_instruction_effect_observation::ParsecInstructionEffectObservation;

mod creche;
#[cfg(test)]
mod creche_tests;
mod delegated;
mod execution;
pub(crate) mod face_contribution;
pub use face_contribution::{
    BodyFaceContributionObserver, CommittedFaceContribution, FaceContributionRefusal,
    FaceContributionScope, ReturnedFaceContribution,
};
mod prepared;
pub(crate) mod residence;
pub(crate) use delegated::preparation_backing_bytes as delegated_preparation_backing_bytes;
pub use delegated::{
    DelegatedBodyPreparationReceipt, DelegatedBodyProgress, DelegatedBodyRequest,
    DelegatedBodyTerminalReceipt, DelegatedKernelFailure, DelegatedKernelFailureCode,
    PreparedDelegatedBody,
};
pub use residence::BodyExecutionResidence;
mod image;
mod startup;
pub use image::ImageBodyRunReport;
use startup::StartupAcknowledgmentValue;
pub use startup::{BodyStartedAcknowledgment, CommittedBodyStartup, StartupChimeCallReceipt};
mod owner_identity;
pub use owner_identity::{StartupOwnerChallenge, StartupOwnerIdentity};
mod member_return_workspace;
pub use member_return_workspace::{
    CapturedMemberReturnFrame, MemberReturnFrame, MemberReturnFrameRefusal,
    MEMBER_RETURN_FRAME_BYTES,
};
mod startup_control_workspace;
pub use startup_control_workspace::{
    StartupMemberControlWorkspace, STARTUP_MEMBER_CONTROL_FRAME_BYTES,
    STARTUP_MEMBER_MAXIMUM_CHIME_RECEIPTS,
};
mod fore;
pub use fore::ChatInteractionHost;
mod chat_receipts;
pub use chat_receipts::PreparedChatReceipts;
mod fore_custody;
pub use fore_custody::{
    BodyForeDeliveryStage, BodyForePendingOutput, BodyForePendingOutputMetadata,
};

mod parsec_terminal;
mod todo_checkpoint;
pub(crate) use parsec_terminal::ParsecTerminalAttachment;
pub use parsec_terminal::{BodyParsecShowObserver, BodyParsecTerminalRoute};

#[derive(Debug, Clone)]
pub struct ObservedKernelEvent {
    pub sequence: u32,
    pub time: crate::body_causal_evidence::BodyEventTimeObservation,
}

pub struct BodyRunRequest<'a> {
    pub wake: &'a Wake,
    pub plan: &'a BodyPlan,
    pub control: &'a RunControl,
    pub keyboard: Option<&'a mut dyn HostedKeyboardAdapter>,
}

/// Acknowledges one bounded Body Fore delivery by borrowing its prepared
/// storage. Returning an error leaves the kernel output unacknowledged.
pub trait BodyForeOutputAdapter {
    fn deliver(&mut self, output: &ExternalForeDelivery) -> Result<(), String>;

    /// False leaves this exact delivery on its Cord until the consumer has room.
    fn output_has_credit(
        &self,
        _port: &conduit_core::PortId,
        _track: conduit_core::ConnectionTrack,
    ) -> bool {
        true
    }

    /// Observe a delivery after the kernel records its terminal acknowledgement.
    /// A failed observation leaves the confirmed delivery in the Body report.
    fn observe_delivered(&mut self, _output: &ExternalForeDelivery) -> Result<(), String> {
        Ok(())
    }

    /// Opt in to funded local output alongside the selected live Patchbay input.
    fn accepts_patchbay_fore_output(&self) -> bool {
        false
    }

    /// Return the admitted resident receiver for this live Fore, if selected.
    fn patchbay_interaction_host(&mut self) -> Option<&mut dyn PatchbayInteractionHost> {
        None
    }

    /// The selected Chat receiver checks requests against its admitted ledger.
    fn chat_interaction_host(&mut self) -> Option<&mut dyn ChatInteractionHost> {
        None
    }
}

/// Installed owner callback for an exact bounded Patchbay Host Call. The
/// receiver verifies current Face/Show evidence before making any change.
pub trait PatchbayInteractionHost {
    fn apply_interaction(&mut self, input: &[u8]) -> conduit_kernel::HostCallOutcome;
}

/// The selected residence and immutable checkpoint namespace for one Play.
pub struct TodoCheckpointSelection<'a> {
    pub root: &'a Path,
    pub identity: crate::todo_durable_resource::CheckpointIdentity,
}

/// The typed input and acknowledged output Fores of one checkpoint Play.
pub struct BodyForeExchange<'a> {
    pub inputs: &'a [ExternalForeInput],
    pub output: &'a mut dyn BodyForeOutputAdapter,
}

/// One finite live producer and its acknowledged output for a waiting Play.
pub struct WaitingTodoFore<'a> {
    pub queue: &'a BodyLiveForeQueue,
    pub output: &'a mut dyn BodyForeOutputAdapter,
}

/// The selected live input queue and its admitted owner receiver.
pub struct WaitingPatchbayFore<'a> {
    pub queue: &'a BodyLiveForeQueue,
    pub output: &'a mut dyn BodyForeOutputAdapter,
}

/// Wake an external producer on every preparation, admission, and start
/// refusal, including paths before the kernel has begun to run.
struct LiveForeTerminalGuard<'a>(&'a [&'a BodyLiveForeQueue]);

impl Drop for LiveForeTerminalGuard<'_> {
    fn drop(&mut self) {
        for queue in self.0 {
            queue.mark_play_terminal();
        }
    }
}

#[derive(Debug)]
pub struct BodyRunReport {
    #[cfg(target_os = "linux")]
    pub(crate) recording_observer:
        Option<conduit_dht11_observation::recording_publication::RecordingCommitObserver>,
    pub play: BodyPlayIdentity,
    /// Historical lifecycle record at start, not a current liveness claim.
    pub wake_at_start: Wake,
    /// Kernel execution disposition; cleanup may independently fail afterward.
    pub terminal: TerminalDisposition,
    pub failure: Option<String>,
    /// Exact kernel Back failure, preserved independently of human diagnostics.
    pub kernel_failure: Option<conduit_kernel::Failure>,
    pub cleanup_failure: Option<String>,
    pub terminal_sign: SignIdentity,
    pub partitions: Vec<KernelIdentityMap>,
    pub requests: Vec<HostCallRequest>,
    pub startup_chimes: Vec<StartupChimeCallReceipt>,
    pub kernel_events: Vec<KernelEvent>,
    /// Receipt-correlated child Signs; a refusal remains distinct from an
    /// empty child stream and never borrows the parent's Sign identity.
    pub scan_child_signs:
        Result<Vec<conduit_composite::ScanChildSignReceipt>, conduit_composite::BoundedScanError>,
    pub scan_cancellation_failed: bool,
    pub scan_output_completion_failed: bool,
    pub each_child_signs: Result<
        Vec<conduit_composite::ScanChildSignReceipt>,
        conduit_composite::BoundedActivationError,
    >,
    pub each_cancellation_failed: bool,
    pub each_output_completion_failed: bool,
    pub fore_deliveries: Vec<ExternalForeDelivery>,
    /// Stopped delivery, including an adapter error with unknown external outcome.
    pub fore_pending_output: Option<BodyForePendingOutput>,
    /// Terminal counts for one live queue. For multiple inputs, inspect each
    /// retained queue handle for its separate disposition.
    pub live_fore_status: Option<BodyLiveForeStatus>,
    pub clock_observations: Vec<ObservedKernelEvent>,
    pub clock_quality: Option<BodyTimeQuality>,
    pub clock_execution_bounds: Option<(MonotonicDuration, MonotonicDuration)>,
}

pub(crate) fn assess_body_clock(
    requirement: &BodyTimeRequirement,
    correlation: &BodyClockCorrelation,
    sample: &MonotonicInstant,
    execution_bounds: Option<(MonotonicDuration, MonotonicDuration)>,
) -> BodyTimeQuality {
    match execution_bounds {
        Some((transport, scheduler)) => {
            requirement.assess_with_execution_bounds(correlation, sample, transport, scheduler)
        }
        None => requirement.assess(correlation, sample),
    }
}

pub(crate) fn assess_continuing_body_clock(
    requirement: &BodyTimeRequirement,
    correlation: &BodyClockCorrelation,
    sample: &MonotonicInstant,
    execution_bounds: Option<(MonotonicDuration, MonotonicDuration)>,
    previous: Option<&BodyTimeQuality>,
) -> BodyTimeQuality {
    if let Some(BodyTimeQuality::Ready { now, .. }) = previous {
        if sample.clock() != now.local_sample.clock() {
            return BodyTimeQuality::Unsupported {
                reason: BodyTimeRefusal::DifferentClock,
            };
        }
        if sample.ticks() < now.local_sample.ticks() {
            return BodyTimeQuality::Unsupported {
                reason: BodyTimeRefusal::Regressed,
            };
        }
    }
    assess_body_clock(requirement, correlation, sample, execution_bounds)
}

impl StdHost {
    /// Execute the exact local workload. Unsupported contracts refuse before
    /// Play; remote, State, fusion and shared-pool composition remain separate.
    /// `Ok` returns execution evidence, not a success claim: callers must inspect
    /// both `terminal` and `cleanup_failure`. Post-execution cleanup never erases
    /// the report or replaces the original execution failure.
    pub fn run_body_plan_to<W: Write, T: TimerAdapter>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
    ) -> Result<BodyRunReport, String> {
        self.run_body_plan_to_with_start(request, output, timer, |_, _| Ok(()))
    }

    pub fn run_body_plan_to_with_start<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        started: F,
    ) -> Result<BodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<(), String>,
    {
        self.run_body_plan_to_with_start_and_clock(
            request, output, timer, None, None, None, None, None, None, started,
        )
    }

    pub fn run_body_plan_to_with_body_time<W: Write, T: TimerAdapter>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        correlation: &BodyClockCorrelation,
    ) -> Result<BodyRunReport, String> {
        self.run_body_plan_to_with_start_and_clock(
            request,
            output,
            timer,
            Some(correlation),
            None,
            None,
            None,
            None,
            None,
            |_, _| Ok(()),
        )
    }

    pub fn run_body_plan_to_with_body_time_bounds<W: Write, T: TimerAdapter>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        correlation: &BodyClockCorrelation,
        transport_uncertainty: MonotonicDuration,
        scheduler_uncertainty: MonotonicDuration,
    ) -> Result<BodyRunReport, String> {
        self.run_body_plan_to_with_start_and_clock(
            request,
            output,
            timer,
            Some(correlation),
            Some((transport_uncertainty, scheduler_uncertainty)),
            None,
            None,
            None,
            None,
            |_, _| Ok(()),
        )
    }

    pub fn run_body_plan_to_with_admitted_body_time<W: Write, T: TimerAdapter>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        admission: &BodyPlanTimeAdmission,
    ) -> Result<BodyRunReport, String> {
        if admission.plan_id() != &request.plan.plan_id {
            return Err("BodyTime admission belongs to a different Body Plan".into());
        }
        let local = admission
            .for_host(&self.advertisement.host_id, &self.advertisement.boot_id)
            .ok_or_else(|| "BodyTime admission does not include this Host/Boot".to_string())?;
        let (transport, scheduler) = local.execution_bounds();
        self.run_body_plan_to_with_body_time_bounds(
            request,
            output,
            timer,
            local.correlation(),
            transport,
            scheduler,
        )
    }

    pub fn run_body_plan_to_with_start_and_body_time<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        output: &mut W,
        timer: &mut T,
        correlation: &BodyClockCorrelation,
        started: F,
    ) -> Result<BodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<(), String>,
    {
        self.run_body_plan_to_with_start_and_clock(
            request,
            output,
            timer,
            Some(correlation),
            None,
            None,
            None,
            None,
            None,
            started,
        )
    }
}

pub(crate) fn finish_body_release(
    result: Result<BodyRunReport, String>,
    release_errors: Vec<String>,
) -> Result<BodyRunReport, String> {
    if release_errors.is_empty() {
        return result;
    }
    let release_failure = format!("Body reservation release: {}", release_errors.join("; "));
    match result {
        Ok(mut report) => {
            report.cleanup_failure = Some(match report.cleanup_failure.take() {
                Some(previous) => format!("{previous}; {release_failure}"),
                None => release_failure,
            });
            Ok(report)
        }
        Err(original) => Err(format!("{original}; {release_failure}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{
        BodyTimeTolerance, BootId, ClockProvenance, HostId, MonotonicClockIdentity, TemporalScale,
    };

    #[test]
    fn continuing_body_clock_refuses_regression_and_basis_replacement() {
        let clock = MonotonicClockIdentity::new(
            HostId::from("host/a"),
            BootId::from("boot/a"),
            "steady".into(),
            TemporalScale::Milliseconds,
            1,
            1,
        )
        .unwrap();
        let initial = MonotonicInstant::new(1_000, clock.clone()).unwrap();
        let correlation = BodyClockCorrelation::new(
            "body/a".into(),
            TemporalScale::Milliseconds,
            1,
            initial.clone(),
            10_000,
            0,
            100,
            1,
            10_000,
            ClockProvenance::External {
                provider_id: "test/source".into(),
                admission_reference: "test/admission".into(),
                policy_id: "test/policy".into(),
            },
        )
        .unwrap();
        let requirement = BodyTimeRequirement::new(
            "body/a".into(),
            BodyTimeTolerance::new(10, TemporalScale::Milliseconds),
            MonotonicDuration::new(100, TemporalScale::Milliseconds),
        )
        .unwrap();
        let ready = assess_body_clock(&requirement, &correlation, &initial, None);
        assert!(matches!(ready, BodyTimeQuality::Ready { .. }));
        assert_eq!(
            assess_continuing_body_clock(
                &requirement,
                &correlation,
                &MonotonicInstant::new(999, clock.clone()).unwrap(),
                None,
                Some(&ready),
            ),
            BodyTimeQuality::Unsupported {
                reason: BodyTimeRefusal::Regressed,
            }
        );
        let replacement = MonotonicClockIdentity::new(
            HostId::from("host/a"),
            BootId::from("boot/b"),
            "steady".into(),
            TemporalScale::Milliseconds,
            1,
            1,
        )
        .unwrap();
        assert_eq!(
            assess_continuing_body_clock(
                &requirement,
                &correlation,
                &MonotonicInstant::new(1_001, replacement).unwrap(),
                None,
                Some(&ready),
            ),
            BodyTimeQuality::Unsupported {
                reason: BodyTimeRefusal::DifferentClock,
            }
        );
    }
}
