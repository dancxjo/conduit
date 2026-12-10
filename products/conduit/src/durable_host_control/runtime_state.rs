//! Composition and affine ownership of one installed Host service runtime.
use super::*;

pub(crate) struct DurableHostRuntime {
    pub(super) target_id: String,
    pub(super) image_content_digest: String,
    pub(super) host: HostSource,
    #[cfg(target_os = "linux")]
    pub(super) residence: Option<
        std::sync::Arc<
            crate::durable_host::selected_host_configuration::body_residence::ResidenceSelection,
        >,
    >,
    pub(super) body_renewal: Option<super::body_run::BodyRenewal>,
    pub(super) birth: Option<body_birth::ServiceBirth>,
    pub(super) birth_root: Option<PathBuf>,
    pub(super) remote_fragment: Option<AdmittedRemoteFragment>,
    pub(super) startup_member: Option<startup_member::MemberRun>,
    pub(super) pending_worker_text: Option<conduit_kernel::scheduler::HostCallRequest>,
    pub(super) pool_member: Option<AdmittedLocalModelPoolMember>,
    pub(super) cancellation_signal: Option<PathBuf>,
    pub(super) next_observation_sequence: u64,
    #[cfg(unix)]
    pub(super) terminal_route: Option<terminal_attach::AttachedTerminalRoute>,
    pub(super) selected_speech_equipment:
        Option<crate::durable_host::selected_speech::AttachedEquipment>,
    pub(super) speech_worker: Option<body::speech::SpeechWorker>,
    pub(super) speech_terminal: Option<serde_json::Value>,
    pub(super) owner_spoken_worker: Option<body::owner_spoken::OwnerSpokenWorker>,
    pub(super) owner_spoken_terminal: Option<serde_json::Value>,
    pub(super) spoken_template_session:
        Option<conduit_std_host::spoken_template_execution::SpokenTemplateExecutionSession>,
}

impl DurableHostRuntime {
    pub(super) fn planning_observations(&mut self) -> Option<PlanningObservations> {
        let HostSource::Bare(host) = &self.host else {
            return None;
        };
        if self.remote_fragment.is_some()
            || self.startup_member_custody_retained()
            || self.speech_worker.is_some()
            || self.owner_spoken_worker.is_some()
            || self.spoken_template_session.is_some()
        {
            return None;
        }
        let sequence = self.next_observation_sequence;
        let sign = SignId::from(format!(
            "{}/planning-resource/{sequence}",
            host.advertisement().boot_id.as_str()
        ));
        let Ok(Some((realizations, observation))) = host.observe_selected_playback(sign) else {
            return None;
        };
        self.next_observation_sequence = sequence.checked_add(1)?;
        Some(PlanningObservations {
            realizations,
            resource_observations: vec![observation],
        })
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn with_residence(
        mut self,
        selection: Option<std::sync::Arc<crate::durable_host::selected_host_configuration::body_residence::ResidenceSelection>>,
    ) -> Self {
        self.residence = selection;
        self
    }
    #[cfg(target_os = "linux")]
    pub(crate) fn selected_residence(
        &self,
    ) -> Option<
        std::sync::Arc<
            crate::durable_host::selected_host_configuration::body_residence::ResidenceSelection,
        >,
    > {
        self.residence.clone()
    }
    pub(crate) fn into_owner_host(self) -> StdHost {
        match self.host {
            HostSource::Bare(host) => *host,
            HostSource::Transitioning => unreachable!("Host transition is synchronous"),
            HostSource::Body { .. } => unreachable!("foreground owner cannot take a service Body"),
        }
    }

    pub(crate) fn new(target_id: String, image_content_digest: String, host: StdHost) -> Self {
        Self {
            target_id,
            image_content_digest,
            host: HostSource::Bare(Box::new(host)),
            #[cfg(target_os = "linux")]
            residence: None,
            body_renewal: None,
            birth: None,
            birth_root: None,
            remote_fragment: None,
            startup_member: None,
            pending_worker_text: None,
            pool_member: None,
            cancellation_signal: None,
            next_observation_sequence: 0,
            #[cfg(unix)]
            terminal_route: None,
            selected_speech_equipment: None,
            speech_worker: None,
            speech_terminal: None,
            owner_spoken_worker: None,
            owner_spoken_terminal: None,
            spoken_template_session: None,
        }
    }

    pub(crate) fn with_selected_speech_equipment(
        mut self,
        equipment: Option<crate::durable_host::selected_speech::AttachedEquipment>,
    ) -> Self {
        self.selected_speech_equipment = equipment;
        self
    }
}
