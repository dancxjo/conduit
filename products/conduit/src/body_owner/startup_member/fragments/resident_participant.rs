//! Ordinary owner-resident kernel custody within the installed cohort.
use super::{
    cohort_completion::ReleaseOutcome, cohort_drive::empty_progress, FragmentRunProgress,
    LocalParticipant,
};
use crate::durable_host::{
    owner::controller::{continuing::patchbay_receiver, runtime_face, Owner},
    owner::retained_source::RetainedPlotSource,
};
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};
use conduit_std_host::{
    body_execution::{
        BodyRunRequest, CommittedBodyStartup, PreparedResidentKernel, ResidentKernelTerminal,
    },
    RunControl, RunControlRequestId, StdHost, ThreadTimer,
};

pub(super) struct ResidentParticipant {
    pub(super) prepared: PreparedResidentKernel,
    control: RunControl,
    committed: bool,
    sender: runtime_face::RuntimeFaceSender,
    receiver: runtime_face::RuntimeFaceReceiver,
    terminal: Option<ResidentKernelTerminal>,
    patchbay: Option<patchbay_receiver::PreparedPatchbay>,
    pub(super) release: ReleaseOutcome,
}

impl ResidentParticipant {
    pub(super) fn prepare(
        host: &mut StdHost,
        wake: &Wake,
        plan: &BodyPlan,
        play: &BodyPlayIdentity,
        sources: &[RetainedPlotSource],
    ) -> Result<Self, String> {
        let control = RunControl::default();
        let patchbay = patchbay_receiver::prepare(host, plan, play, sources, control.clone())?;
        let (sender, receiver) = runtime_face::channel();
        let prepared = host.prepare_resident_kernel(
            &BodyRunRequest {
                wake,
                plan,
                control: &control,
                keyboard: None,
            },
            play,
            &mut ThreadTimer,
            patchbay
                .as_ref()
                .map(patchbay_receiver::PreparedPatchbay::queue),
            true,
        )?;
        Ok(Self {
            prepared,
            control,
            committed: false,
            sender,
            receiver,
            terminal: None,
            patchbay,
            release: ReleaseOutcome::Pending,
        })
    }

    pub(super) fn commit(&mut self, startup: &CommittedBodyStartup) -> Result<(), String> {
        self.prepared.commit(startup)?;
        self.committed = true;
        Ok(())
    }

    pub(super) fn abort(&mut self, host: &mut StdHost) -> Result<(), String> {
        let result = self.prepared.abort(host);
        self.release = if result.is_ok() {
            ReleaseOutcome::Released
        } else {
            ReleaseOutcome::Unknown
        };
        result
    }

    pub(super) fn publish_patchbay(&self, owner: &mut Owner) {
        owner.runtime_patchbay = self.patchbay.clone();
    }

    pub(super) fn drive(&mut self, host: &StdHost) -> Result<FragmentRunProgress, String> {
        let drained = self.prepared.advance(
            host,
            &mut ThreadTimer,
            &self.control,
            &mut self
                .patchbay
                .as_mut()
                .map(patchbay_receiver::PreparedPatchbay::output),
            &mut Some(&mut self.sender),
        )?;
        Ok(FragmentRunProgress {
            kernels_drained: drained,
            ..empty_progress()
        })
    }

    pub(super) fn publish_faces(&self, owner: &mut Owner) -> Result<(), String> {
        self.receiver.progress(owner)
    }

    pub(super) fn drive_stop(&mut self, host: &StdHost) -> Result<bool, String> {
        if !self.control.stop_requested() {
            self.control
                .request_stop(RunControlRequestId::new("installed/cohort-resident-stop")?)
                .map_err(|_| "resident Stop was already requested")?;
        }
        Ok(self.drive(host)?.kernels_drained)
    }

    pub(super) fn finish(&mut self, host: &mut StdHost) -> Result<(), String> {
        if self.release == ReleaseOutcome::Released {
            return Ok(());
        }
        self.release = ReleaseOutcome::Unknown;
        let report = self.prepared.finish(host, &mut ThreadTimer)?;
        let cleanup_failure = report.cleanup_failure.clone();
        self.terminal = Some(report);
        if let Some(error) = cleanup_failure {
            return Err(error);
        }
        self.release = ReleaseOutcome::Released;
        Ok(())
    }

    pub(super) fn stop_after_interruption(&mut self, host: &mut StdHost) -> Result<bool, String> {
        if !self.committed {
            self.abort(host)?;
        } else {
            if !self.drive_stop(host)? {
                return Ok(false);
            }
            self.finish(host)?;
        }
        Ok(true)
    }

    pub(super) fn receipt(&self) -> serde_json::Value {
        serde_json::json!({
            "release": self.release,
            "terminal": self.terminal.as_ref().map(|result| serde_json::json!({
                "disposition": result.terminal,
                "failure": result.failure,
                "cleanup_failure": result.cleanup_failure,
            })),
        })
    }
}

pub(super) fn prepare_mixed_owner(
    host: &mut StdHost,
    wake: &Wake,
    plan: &BodyPlan,
    expires_at_millis: u64,
    sources: &[RetainedPlotSource],
) -> Result<
    (
        BodyPlayIdentity,
        Option<LocalParticipant>,
        ResidentParticipant,
    ),
    String,
> {
    let complement_started = std::time::Instant::now();
    let (play, complement) = host.prepare_owner_fragment_complement(wake, plan)?;
    super::super::carrier::startup_timing("owner-complement-prepare", complement_started);
    let mut local =
        complement.map(|prepared| LocalParticipant::from_prepared(prepared, expires_at_millis));
    let resident_started = std::time::Instant::now();
    match ResidentParticipant::prepare(host, wake, plan, &play, sources) {
        Ok(resident) => {
            super::super::carrier::startup_timing("resident-prepare", resident_started);
            Ok((play, local, resident))
        }
        Err(error) => {
            release_unstarted_owner(host, local.as_mut(), None)?;
            Err(error)
        }
    }
}

pub(super) fn release_unstarted_owner(
    host: &mut StdHost,
    local: Option<&mut LocalParticipant>,
    resident: Option<&mut ResidentParticipant>,
) -> Result<(), String> {
    let resident = resident.map(|resident| resident.abort(host)).transpose();
    let local = local.map(|local| local.release_prepared(host)).transpose();
    resident.and(local).map(|_| ())
}
