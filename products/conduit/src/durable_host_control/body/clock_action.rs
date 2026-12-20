//! Exact Face actions for owner lifecycle, clock and notebook navigation.
use super::*;

impl DurableHostRuntime {
    fn owned_body_patchbay_action(
        &mut self,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<serde_json::Value, String> {
        use crate::durable_host_control::body_run::OwnedRunWorker;
        use std::time::{Duration, Instant};

        let deadline =
            Instant::now() + super::CONTROL_DEADLINE.saturating_sub(Duration::from_millis(250));
        let HostSource::Body { owner, running, .. } = &mut self.host else {
            return Err("installed Host does not own a live Body session".into());
        };
        if !matches!(running, Some(OwnedRunWorker::Cohort(_))) {
            return owner.apply_runtime_patchbay_action(show, interaction, deadline);
        }

        let play = owner.stage_runtime_patchbay_action(show, interaction)?;
        while Instant::now() < deadline {
            self.progress_owned_body()?;
            let HostSource::Body { owner, .. } = &mut self.host else {
                return Err("control-outcome-unknown".into());
            };
            if let Some(result) = owner.take_runtime_patchbay_action(&play, show, interaction)? {
                return Ok(result);
            }
        }
        Err("control-outcome-unknown".into())
    }

    pub(crate) fn owned_body_local_interaction(
        &mut self,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<serde_json::Value, String> {
        #[cfg(unix)]
        if self
            .terminal_route
            .as_ref()
            .is_some_and(|route| route.show.show_id == show.show_id)
        {
            return Err("terminal-owner-route-read-only".into());
        }
        self.owned_body_clock_action(None, show, interaction)
    }

    pub(crate) fn owned_body_browser_interaction(
        &mut self,
        window_id: &str,
        binding: &conduit_core::LinkBindingId,
        request: &OwnerFaceSnapshotRequest,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<serde_json::Value, String> {
        {
            let HostSource::Body { owner, .. } = &mut self.host else {
                return Err("installed Host does not own a live Body session".into());
            };
            if let Some(result) = owner.navigate_acknowledged_browser_face(
                window_id,
                binding,
                request,
                show,
                interaction,
            )? {
                return Ok(result);
            }
            owner.validate_browser_mask_interaction(
                window_id,
                binding,
                request,
                show,
                interaction,
            )?;
        }
        self.owned_body_clock_action(Some(request), show, interaction)
    }

    /// The existing native guest return remains a distinct attended carrier;
    /// it does not borrow the browser window's selected route.
    pub(crate) fn owned_body_native_guest_interaction(
        &mut self,
        request: &OwnerFaceSnapshotRequest,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<serde_json::Value, String> {
        let HostSource::Body { owner, .. } = &mut self.host else {
            return Err("installed Host does not own a live Body session".into());
        };
        owner.validate_native_mask_interaction(request, show, interaction)?;
        self.owned_body_clock_action(Some(request), show, interaction)
    }

    fn owned_body_clock_action(
        &mut self,
        browser: Option<&OwnerFaceSnapshotRequest>,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<serde_json::Value, String> {
        if interaction.action_id == conduit_chat::CHAT_SEND_ACTION {
            let HostSource::Body { owner, .. } = &self.host else {
                return Err("installed Host does not own a live Body session".into());
            };
            let face = if let Some(request) = browser {
                let face = owner.face_snapshot(request)?;
                if show.show.host_id != request.host_id
                    || show.show.boot_id != request.boot_id
                    || show.show.body_id.as_ref() != Some(&request.body_id)
                    || show.face_id != face.identity
                    || show.face_revision != face.revision
                {
                    return Err("browser-show-basis-mismatch".into());
                }
                face
            } else {
                owner.local_face_snapshot()?
            };
            let admission = owner.submit_resident_chat(&face, show, interaction)?;
            return match admission {
                conduit_std_host::BodyLiveForeAdmission::Accepted { sequence } => {
                    Ok(serde_json::json!({
                        "schema": "conduit.body/chat-interaction-staged@1",
                        "interaction_id": interaction.identity.as_str(),
                        "queue_sequence": sequence,
                        "outcome": "staged",
                    }))
                }
                conduit_std_host::BodyLiveForeAdmission::Full => {
                    Err("resident-chat-pressure".into())
                }
            };
        }
        if interaction.action_id.starts_with("patchbay.") {
            return self.owned_body_patchbay_action(show, interaction);
        }
        let action = {
            let HostSource::Body { owner, .. } = &self.host else {
                return Err("installed Host does not own a live Body session".into());
            };
            if let Some(request) = browser {
                // Membership and the current Host/Boot remain distinct from
                // the action's exact Face and acknowledged Show basis.
                let face = owner.face_snapshot(request)?;
                if show.show.host_id != request.host_id
                    || show.show.boot_id != request.boot_id
                    || show.show.body_id.as_ref() != Some(&request.body_id)
                    || show.face_id != face.identity
                    || show.face_revision != face.revision
                {
                    return Err("browser-show-basis-mismatch".into());
                }
            }
            if interaction.action_id.starts_with("todo.")
                || interaction.action_id.starts_with("thermostat.")
                || interaction.action_id.starts_with("notebook.")
            {
                None
            } else {
                Some(owner.resolve_clock_interaction(show, interaction)?)
            }
        };
        let Some(action) = action else {
            #[cfg(target_os = "linux")]
            if interaction.action_id.starts_with("notebook.") {
                return self.submit_owned_notebook_action(show, interaction);
            }
            return if interaction.action_id.starts_with("thermostat.") {
                self.submit_owned_thermostat_action(show, interaction)
            } else {
                self.submit_owned_todo_action(show, interaction)
            };
        };
        match action {
            crate::durable_host::owner::ClockAction::HomeNavigation => {
                let HostSource::Body { owner, .. } = &mut self.host else {
                    unreachable!("navigation was checked on its current owner");
                };
                owner.navigate_home_inspection(show, interaction)
            }
            crate::durable_host::owner::ClockAction::NotebookNavigation => {
                let HostSource::Body { owner, .. } = &mut self.host else {
                    unreachable!("navigation was checked on its current owner");
                };
                owner.navigate_notebook(show, interaction)
            }
            crate::durable_host::owner::ClockAction::ChangeInterval => {
                let HostSource::Body {
                    owner,
                    root,
                    running,
                } = &mut self.host
                else {
                    unreachable!("clock action was validated on an installed Body")
                };
                if running.is_some() {
                    return Err("clock-play-must-lull".into());
                }
                owner.apply_clock_interval_interaction(root, show, interaction)
            }
            crate::durable_host::owner::ClockAction::Start => {
                self.start_owned_body(crate::durable_host::owner::CLOCK_RUN_MAXIMUM_MILLIS, None)?;
                Ok(serde_json::json!({
                    "schema":"conduit.body/clock-start-requested@1",
                    "body_id":show.show.body_id,
                    "prior_face_id":interaction.face_id,
                    "prior_show_id":interaction.show_id,
                    "interaction_id":interaction.identity.as_str(),
                    "maximum_millis":crate::durable_host::owner::CLOCK_RUN_MAXIMUM_MILLIS,
                    "play_state":"preparing"
                }))
            }
            crate::durable_host::owner::ClockAction::Lull => {
                let (play, _) = self.request_owned_body_lull()?;
                Ok(serde_json::json!({
                    "schema":"conduit.body/clock-lull-requested@1",
                    "body_id":show.show.body_id,
                    "prior_face_id":interaction.face_id,
                    "prior_show_id":interaction.show_id,
                    "interaction_id":interaction.identity.as_str(),
                    "active_play_id":play,
                    "play_state":"stop-requested"
                }))
            }
        }
    }
}
