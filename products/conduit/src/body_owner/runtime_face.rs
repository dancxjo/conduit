//! Bounded transfer of kernel-committed Home Faces to the installed owner.
use super::Owner;
use conduit_std_host::body_execution::{
    BodyFaceContributionObserver, CommittedFaceContribution, FaceContributionRefusal,
    ReturnedFaceContribution,
};
use std::{
    cell::Cell,
    sync::mpsc::{self, Receiver, SyncSender, TrySendError},
};
#[path = "runtime_face/ambient_cadence.rs"]
mod ambient_cadence;

pub(super) struct RuntimeFaceSender(SyncSender<CommittedFaceContribution>);
pub(super) struct RuntimeFaceReceiver {
    incoming: Receiver<CommittedFaceContribution>,
    last_request: Cell<Option<conduit_kernel::RequestId>>,
    last_clock_request: Cell<Option<conduit_kernel::RequestId>>,
}

pub(super) fn channel() -> (RuntimeFaceSender, RuntimeFaceReceiver) {
    let (sender, receiver) = mpsc::sync_channel(1);
    (
        RuntimeFaceSender(sender),
        RuntimeFaceReceiver {
            incoming: receiver,
            last_request: Cell::new(None),
            last_clock_request: Cell::new(None),
        },
    )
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
        if let Ok(frame) = self.incoming.try_recv() {
            if frame.scope().is_retired() {
                return Ok(());
            }
            let placement = owner
                .runtime_face_current_placement(&frame)
                .ok_or("resident Face differs from the current Body execution")?;
            let clock = placement.implementation_id.as_str()
                == conduit_std_offers::AMBIENT_CLOCK_FACE_IMPLEMENTATION;
            let (previous, last_request) = if clock {
                (owner.runtime_clock_face.as_ref(), &self.last_clock_request)
            } else {
                (owner.runtime_face.as_ref(), &self.last_request)
            };
            if previous.is_some_and(|previous| {
                !previous.scope().is_retired()
                    && previous.scope().placement() != frame.scope().placement()
            }) {
                return Err("resident Face differs from its retained route".into());
            }
            if last_request
                .get()
                .is_some_and(|previous| previous >= frame.request())
            {
                return Err("resident Face request did not advance on its exact route".into());
            }
            last_request.set(Some(frame.request()));
            if previous.is_some_and(|previous| {
                !previous.scope().is_retired()
                    && (previous.fragment() == frame.fragment()
                        || ambient_cadence::same_presented_minute(
                            previous.fragment(),
                            frame.fragment(),
                        ))
            }) {
                return Ok(());
            }
            // A selected Patchbay inspection keeps its Show when its hidden
            // sources change. A clock already supplied by the primary Face
            // also leaves the published revision alone.
            let visible_clock = !clock
                || owner
                    .current_resident_face(owner.runtime_face.as_ref())
                    .is_none_or(|primary| offers_separate_clock(primary, frame.fragment()));
            if visible_clock
                && (!owner.patchbay_inspection || owner.current_home_fragment().is_none())
            {
                owner.advance_runtime_face_revision()?;
            }
            if clock {
                owner.runtime_clock_face = Some(frame);
            } else {
                owner.runtime_face = Some(frame);
            }
        }
        Ok(())
    }
}

impl Owner {
    /// Adopt the clock committed by the protected local member kernel.
    pub(crate) fn retain_cohort_clock_face(
        &mut self,
        frame: CommittedFaceContribution,
    ) -> Result<bool, String> {
        if frame.scope().is_retired() {
            return Ok(false);
        }
        let selected = self.runtime_face_current_placement(&frame);
        if selected.is_none_or(|gear| {
            gear.implementation_id.as_str() != conduit_std_offers::AMBIENT_CLOCK_FACE_IMPLEMENTATION
        }) {
            return Err("cohort civil clock differs from the selected resident placement".into());
        }
        if let Some(previous) = self
            .runtime_clock_face
            .as_ref()
            .filter(|previous| !previous.scope().is_retired())
        {
            if previous.scope().placement() != frame.scope().placement()
                || previous.request() >= frame.request()
            {
                return Err("cohort civil clock did not advance on the selected route".into());
            }
            if previous.fragment() == frame.fragment()
                || ambient_cadence::same_presented_minute(previous.fragment(), frame.fragment())
            {
                return Ok(false);
            }
        }
        let visible = self
            .current_resident_face(self.runtime_face.as_ref())
            .is_none_or(|primary| offers_separate_clock(primary, frame.fragment()));
        if visible && (!self.patchbay_inspection || self.current_home_fragment().is_none()) {
            self.advance_runtime_face_revision()?;
        }
        self.runtime_clock_face = Some(frame);
        Ok(true)
    }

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
        self.current_resident_face(self.runtime_face.as_ref())
            .or_else(|| self.current_resident_face(self.runtime_clock_face.as_ref()))
    }

    pub(super) fn alongside_clock_fragment(
        &self,
        primary: &conduit_face::FaceFragment,
    ) -> Option<&conduit_face::FaceFragment> {
        self.current_resident_face(self.runtime_clock_face.as_ref())
            .filter(|clock| offers_separate_clock(primary, clock))
    }

    fn current_resident_face<'a>(
        &self,
        frame: Option<&'a CommittedFaceContribution>,
    ) -> Option<&'a conduit_face::FaceFragment> {
        frame
            .filter(|frame| {
                !frame.scope().is_retired() && self.runtime_face_scope_matches_current(frame)
            })
            .map(CommittedFaceContribution::fragment)
    }

    pub(super) fn runtime_face_scope_matches_current(
        &self,
        frame: &CommittedFaceContribution,
    ) -> bool {
        self.runtime_face_current_placement(frame).is_some()
    }

    fn runtime_face_current_placement(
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

fn offers_separate_clock(
    primary: &conduit_face::FaceFragment,
    clock: &conduit_face::FaceFragment,
) -> bool {
    clock.basis.checked_plot_id != primary.basis.checked_plot_id
        && !primary.subjects.iter().any(|subject| {
            matches!(&subject.role, conduit_face::FaceRole::Semantic(kind)
                if kind.as_str() == "time/civil-observation")
        })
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

#[cfg(test)]
#[test]
fn resident_clock_is_visible_alongside_chat_without_duplicating_an_existing_clock() {
    use conduit_face::{FaceContributionBasis, FaceFragment, FaceRole, FaceSubject};

    let fragment = |plot: &str, role| FaceFragment {
        basis: FaceContributionBasis {
            checked_plot_id: conduit_core::CheckedPlotId::from(plot),
            plan_id: "plan/clock-and-chat".into(),
            active_play_id: "play/clock-and-chat".into(),
            required_interaction_context: None,
        },
        subjects: vec![FaceSubject {
            identity: "current".into(),
            role,
            name: "Current".into(),
        }],
        relationships: vec![],
        composition: vec![],
        properties: vec![],
        text: vec![],
        actions: vec![],
        disclosures: vec![],
        temporal_references: vec![],
        temporal_facts: vec![],
    };
    let civil_clock = || FaceRole::Semantic(conduit_core::kind_id("time/civil-observation"));
    let clock = fragment("checked/clock", civil_clock());
    let chat = fragment("checked/chat", FaceRole::Document);
    let combined_home = fragment("checked/home", civil_clock());
    assert!(offers_separate_clock(&chat, &clock));
    assert!(!offers_separate_clock(&clock, &clock));
    assert!(!offers_separate_clock(&combined_home, &clock));
}
