//! Ordinary owner-resident kernel custody within the installed cohort.
use super::{chat_ingress::ResidentChatIngress, cohort_completion::ReleaseOutcome};
use crate::durable_host::{
    owner::controller::{continuing::patchbay_receiver, runtime_face, Owner},
    owner::retained_source::RetainedPlotSource,
};
use conduit_body::{BodyPlan, BodyPlayIdentity, PreparedBodyFragment, Wake};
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
    pub(super) chat: Option<ResidentChatIngress>,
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
        let patchbay = patchbay_receiver::prepare(host, wake, plan, sources, control.clone())?;
        let scope = PreparedBodyFragment::prepare_for_host(wake, plan, play, host.advertisement())
            .map_err(|_| "resident chat requires the exact current Body assignment")?;
        let chat = ResidentChatIngress::prepare(scope, control.clone())?;
        let queues = [
            patchbay
                .as_ref()
                .map(patchbay_receiver::PreparedPatchbay::queue),
            chat.as_ref().map(ResidentChatIngress::queue),
        ];
        let queues: Vec<_> = queues.into_iter().flatten().collect();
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
            &queues,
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
            chat,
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

    pub(super) fn publish_conversation_context(owner: &Owner) -> Result<(), String> {
        let scope = owner
            .session
            .realization()
            .ok_or("owner Started scope is absent")?;
        let host = owner.host.current();
        let selected = scope
            .plan
            .plots
            .iter()
            .flat_map(|resident| &resident.plan.fragments)
            .filter(|fragment| fragment.host_id == host.advertisement().host_id)
            .flat_map(|fragment| &fragment.placements)
            .any(|gear| {
                gear.implementation_id.as_str()
                    == conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION
            });
        if !selected {
            return Ok(());
        }
        let evidence = owner.session.evidence();
        let context = conduit_body::BodyConversationContext::from_current_realization(
            &evidence.friendly_name,
            &evidence.body,
            scope,
            None,
            &[],
            0,
        )
        .map_err(|error| format!("project committed Body conversation context: {error:?}"))?;
        host.body_conversation_context_source()
            .ok_or("resident Plan selected Body context without an admitted owner source")?
            .replace(&context)
            .map_err(|error| format!("publish committed Body conversation context: {error:?}"))?;
        Ok(())
    }

    pub(super) fn publish_patchbay(&self, owner: &mut Owner) {
        owner.runtime_patchbay = self.patchbay.clone();
    }

    pub(super) fn drive(&mut self, host: &StdHost) -> Result<bool, String> {
        self.prepared.advance(
            host,
            &mut ThreadTimer,
            &self.control,
            &mut self
                .patchbay
                .as_mut()
                .map(patchbay_receiver::PreparedPatchbay::output),
            &mut Some(&mut self.sender),
        )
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
        self.drive(host)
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
