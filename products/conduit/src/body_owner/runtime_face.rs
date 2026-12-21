//! Bounded transfer of kernel-committed resident Faces to the installed owner.
use super::Owner;
use conduit_std_host::body_execution::{
    BodyFaceContributionObserver, CommittedFaceContribution, FaceContributionRefusal,
    ReturnedFaceContribution,
};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
#[path = "runtime_face/ambient_cadence.rs"]
mod ambient_cadence;

pub(super) struct RuntimeFaceSender(SyncSender<CommittedFaceContribution>);
pub(super) struct RuntimeFaceReceiver {
    incoming: Receiver<CommittedFaceContribution>,
}
pub(super) struct RuntimeFaces {
    slots: [Option<RetainedFace>; conduit_face::MAX_FACE_CONTRIBUTIONS],
}
struct RetainedFace {
    frame: CommittedFaceContribution,
    latest_request: conduit_kernel::RequestId,
}

impl RuntimeFaces {
    pub(super) const fn new() -> Self {
        Self {
            slots: [const { None }; conduit_face::MAX_FACE_CONTRIBUTIONS],
        }
    }

    fn current(&self) -> impl Iterator<Item = &CommittedFaceContribution> {
        self.slots
            .iter()
            .flatten()
            .map(|retained| &retained.frame)
            .filter(|frame| !frame.scope().is_retired())
    }

    #[cfg(test)]
    pub(super) fn first(&self) -> Option<&CommittedFaceContribution> {
        self.current().next()
    }

    pub(super) fn clear(&mut self) -> bool {
        let had_frames = self.slots.iter().any(Option::is_some);
        *self = Self::new();
        had_frames
    }

    fn compact(&mut self) -> bool {
        let mut retired = false;
        let mut next = 0;
        for index in 0..self.slots.len() {
            if let Some(entry) = self.slots[index].take() {
                if !entry.frame.scope().is_retired() {
                    self.slots[next] = Some(entry);
                    next += 1;
                } else {
                    retired = true;
                }
            }
        }
        retired
    }

    fn position(&self, frame: &CommittedFaceContribution) -> Result<usize, String> {
        let route = frame.scope();
        if let Some((index, previous)) = self.slots.iter().enumerate().find_map(|(index, slot)| {
            let previous = slot.as_ref()?;
            let scope = previous.frame.scope();
            (!scope.is_retired() && scope.plot().checked_plot_id == route.plot().checked_plot_id)
                .then_some((index, previous))
        }) {
            let scope = previous.frame.scope();
            if scope.fragment() != route.fragment()
                || scope.placement() != route.placement()
                || scope.call() != route.call()
                || scope.node() != route.node()
                || previous.latest_request >= frame.request()
            {
                return Err(
                    "resident Face differs from its retained route or request order".into(),
                );
            }
            return Ok(index);
        }
        self.slots
            .iter()
            .position(Option::is_none)
            .ok_or_else(|| "resident Face contribution capacity exhausted".into())
    }
}

pub(super) fn channel() -> (RuntimeFaceSender, RuntimeFaceReceiver) {
    let (sender, incoming) = mpsc::sync_channel(1);
    (RuntimeFaceSender(sender), RuntimeFaceReceiver { incoming })
}

impl BodyFaceContributionObserver for RuntimeFaceSender {
    fn contribute(
        &mut self,
        contribution: CommittedFaceContribution,
    ) -> Result<(), ReturnedFaceContribution> {
        self.0.try_send(contribution).map_err(|error| match error {
            TrySendError::Full(contribution) => ReturnedFaceContribution {
                contribution,
                refusal: FaceContributionRefusal::Pressure,
            },
            TrySendError::Disconnected(contribution) => ReturnedFaceContribution {
                contribution,
                refusal: FaceContributionRefusal::Revoked,
            },
        })
    }
}

impl RuntimeFaceReceiver {
    pub(super) fn progress(&self, owner: &mut Owner) -> Result<(), String> {
        if owner.runtime_faces.compact() {
            owner.advance_runtime_face_revision()?;
        }
        if let Ok(frame) = self.incoming.try_recv() {
            if frame.scope().is_retired() {
                return Ok(());
            }
            let placement = owner
                .runtime_face_placement(&frame)
                .ok_or("resident Face differs from the current Body execution")?;
            let chat = is_resident_chat(placement);
            let current_home = owner.current_home_fragment();
            let changes_home = !chat
                && current_home.is_none_or(|previous| {
                    previous.basis.checked_plot_id == frame.fragment().basis.checked_plot_id
                });
            let home_was_absent = current_home.is_none();
            let index = owner.runtime_faces.position(&frame)?;
            let previous = owner.runtime_faces.slots[index].as_mut();
            if let Some(previous) = previous.filter(|item| !item.frame.scope().is_retired()) {
                if previous.frame.fragment() == frame.fragment()
                    || ambient_cadence::same_presented_minute(
                        previous.frame.fragment(),
                        frame.fragment(),
                    )
                {
                    previous.latest_request = frame.request();
                    return Ok(());
                }
            }
            if (chat && owner.resident_chat_is_visible())
                || (changes_home && (!owner.patchbay_inspection || home_was_absent))
            {
                owner.advance_runtime_face_revision()?;
            }
            owner.runtime_faces.slots[index] = Some(RetainedFace {
                latest_request: frame.request(),
                frame,
            });
        }
        Ok(())
    }
}

impl Owner {
    pub(crate) fn has_current_home_navigation(&self, face: &conduit_face::Face) -> bool {
        (self.current_home_fragment().is_some() || self.runtime_patchbay.is_some())
            && face.actions.iter().any(|action| {
                action.availability.is_available()
                    && action.arguments.is_empty()
                    && matches!(
                        action.intent.as_str(),
                        "conduit.intent/open-inspection@1"
                            | "conduit.intent/open-body-overview@1"
                            | "conduit.intent/open-plot-library@1"
                    )
            })
    }

    pub(crate) fn navigate_home_inspection(
        &mut self,
        show: &conduit_face::MaskShow,
        interaction: &conduit_face::FaceInteraction,
    ) -> Result<serde_json::Value, String> {
        let current = self.project_body_face(None)?;
        show.validate(&current.face)
            .map_err(|error| format!("stale inspection Show: {error:?}"))?;
        interaction
            .validate_against(&current.face, show)
            .map_err(|error| format!("inspection interaction refused: {error:?}"))?;
        let action = current
            .resolve_operator_action(interaction.face_revision, &interaction.action_id)
            .map_err(|error| format!("inspection action refused: {error:?}"))?;
        self.apply_inspection_navigation(&action.kind, show, interaction)
    }

    pub(super) fn apply_inspection_navigation(
        &mut self,
        action: &conduit_face::FaceOperatorActionKind,
        show: &conduit_face::MaskShow,
        interaction: &conduit_face::FaceInteraction,
    ) -> Result<serde_json::Value, String> {
        use conduit_face::FaceOperatorActionKind;
        let (inspect, patchbay, library) = match action {
            FaceOperatorActionKind::OpenInspection(plot)
                if self
                    .runtime_patchbay
                    .as_ref()
                    .is_some_and(|route| route.matches_plot(plot)) =>
            {
                (false, true, false)
            }
            FaceOperatorActionKind::OpenInspection(plot)
                if self
                    .current_home_fragment()
                    .is_some_and(|home| *plot == home.basis.checked_plot_id) =>
            {
                (true, false, false)
            }
            FaceOperatorActionKind::OpenOverview => (false, false, false),
            FaceOperatorActionKind::OpenLibrary => (false, false, true),
            _ => return Err("action does not target a current inspection".into()),
        };
        if self.runtime_face_inspection != inspect
            || self.patchbay_inspection != patchbay
            || self.runtime_face_library != library
        {
            self.advance_runtime_face_revision()?;
            self.runtime_face_inspection = inspect;
            self.patchbay_inspection = patchbay;
            self.runtime_face_library = library;
        }
        Ok(serde_json::json!({
            "schema": "conduit.body/inspection-navigation@1",
            "body_id": show.show.body_id,
            "prior_face_id": interaction.face_id,
            "prior_show_id": interaction.show_id,
            "interaction_id": interaction.identity.as_str(),
            "context": if patchbay { "patchbay" } else if inspect { "inspection" } else if library { "library" } else { "overview" }
        }))
    }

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

    pub(super) fn advance_runtime_face_revision(&mut self) -> Result<(), String> {
        self.runtime_face_updates = self
            .runtime_face_updates
            .checked_add(1)
            .ok_or("Home Face revision exhausted")?;
        Ok(())
    }

    pub(super) fn projected_face_revision(&self) -> Result<u64, String> {
        self.session
            .evidence()
            .last_sequence()
            .checked_add(self.runtime_face_updates)
            .ok_or_else(|| "Body Face revision exhausted".into())
    }

    pub(super) fn current_home_fragment(&self) -> Option<&conduit_face::FaceFragment> {
        self.runtime_faces.current().find_map(|frame| {
            self.runtime_face_placement(frame)
                .filter(|placement| !is_resident_chat(placement))
                .map(|_| frame.fragment())
        })
    }

    pub(super) fn resident_chat_is_visible(&self) -> bool {
        !self.runtime_face_library && !self.runtime_face_inspection && !self.patchbay_inspection
    }

    pub(super) fn current_chat_fragment(
        &self,
    ) -> Result<Option<&conduit_face::FaceFragment>, String> {
        let mut frames = self.runtime_faces.current().filter_map(|frame| {
            self.runtime_face_placement(frame)
                .filter(|placement| is_resident_chat(placement))
                .map(|_| frame.fragment())
        });
        let selected = frames.next();
        if frames.next().is_some() {
            return Err("current Body has multiple resident Chat contributions".into());
        }
        Ok(selected)
    }

    #[cfg(test)]
    pub(super) fn runtime_face_scope_matches_current(
        &self,
        frame: &CommittedFaceContribution,
    ) -> bool {
        self.runtime_face_placement(frame).is_some()
    }

    fn runtime_face_placement(
        &self,
        frame: &CommittedFaceContribution,
    ) -> Option<&conduit_core::PlannedGear> {
        if self.workset_recovery_required || self.execution_persistence_pending {
            return None;
        }
        let scope = frame.scope();
        let host = self.host.advertisement();
        let realization = self.session.realization()?;
        let play = realization.play.as_ref()?;
        if play != scope.body_play()
            || self.session.evidence().body_id != play.body_id
            || realization.wake.body_id != play.body_id
            || realization.wake.wake_id != play.wake_id
            || realization.plan.plan_id != play.plan_id
            || realization
                .plan
                .validate_for_borrowed(&realization.wake)
                .is_err()
            || !play.validate_for_borrowed(&realization.plan)
            || scope.host() != &host.host_id
            || scope.boot() != &host.boot_id
            || frame.fragment().basis.checked_plot_id != scope.plot().checked_plot_id
            || frame.fragment().basis.plan_id != play.plan_id
            || frame.fragment().basis.active_play_id != play.active_play_id
            || frame
                .fragment()
                .basis
                .required_interaction_context
                .is_some()
        {
            return None;
        }
        realization
            .plan
            .plots
            .iter()
            .filter(|entry| {
                entry.plan.plan_id == *scope.partition_plan()
                    && entry.plot.source_document_id == scope.plot().source_document_id
                    && entry.plot.checked_plot_id == scope.plot().checked_plot_id
                    && self
                        .session
                        .evidence()
                        .body
                        .workset
                        .plots()
                        .contains(&entry.plot)
            })
            .flat_map(|entry| &entry.plan.fragments)
            .filter(|fragment| {
                fragment.fragment_id == *scope.fragment()
                    && fragment.expanded_plot_id == scope.plot().expanded_plot_id
                    && fragment.host_id == *scope.host()
                    && fragment.boot_id == *scope.boot()
                    && fragment.offer_generation == host.offer_generation
            })
            .flat_map(|fragment| &fragment.placements)
            .find(|placement| {
                placement.placement_id == *scope.placement()
                    && placement.host_id == *scope.host()
                    && placement.boot_id == *scope.boot()
                    && placement.host_calls.get(scope.call().0 as usize).is_some()
            })
    }
}

fn is_resident_chat(placement: &conduit_core::PlannedGear) -> bool {
    placement.kind_id.as_str() == conduit_chat::RESIDENT_CHAT_FACE_PUBLICATION_KIND
        && placement.implementation_id.as_str()
            == conduit_std_offers::RESIDENT_CHAT_FACE_IMPLEMENTATION
}

#[cfg(test)]
#[test]
fn home_library_navigation_keeps_the_body_and_rejects_the_retired_show() {
    use conduit_face::FaceInteraction;

    let (root, mut owner) = crate::durable_host::owner::service_workset_fixture();
    let navigation = |owner: &Owner, intent| {
        let face = owner.project_body_face(None).unwrap().face;
        let offered = face
            .actions
            .iter()
            .find(|action| action.intent == intent)
            .unwrap();
        let show = crate::mask_test_common::available_mask_show(&face);
        let interaction =
            FaceInteraction::new(&face, &show, &offered.identity, &offered.target, vec![], 1)
                .unwrap();
        (show, interaction)
    };
    let (show, interaction) = navigation(&owner, "conduit.intent/open-plot-library@1");
    let result = owner.navigate_home_inspection(&show, &interaction).unwrap();
    assert_eq!(result["context"], "library");
    let library = owner.project_body_face(None).unwrap().face;
    assert!(library.interaction_context.identity.contains("/library/"));
    assert!(library
        .subjects
        .iter()
        .any(|subject| subject.name == "Plots library"));
    assert!(library.composition.is_empty());
    assert_eq!(library.basis.body_id, show.show.body_id);
    assert!(owner.navigate_home_inspection(&show, &interaction).is_err());

    let (show, interaction) = navigation(&owner, "conduit.intent/open-body-overview@1");
    let result = owner.navigate_home_inspection(&show, &interaction).unwrap();
    assert_eq!(result["context"], "overview");
    assert!(owner
        .project_body_face(None)
        .unwrap()
        .face
        .interaction_context
        .identity
        .contains("/overview/"));
    std::fs::remove_dir_all(root).unwrap();
}
