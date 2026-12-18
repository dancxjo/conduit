//! One bounded renderer-neutral semantic surface for a current body.

use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use conduit_body::{Body, BodyState, Wake};
use conduit_core::{ActivePlayId, CheckedPlotId, PlanId, SourceDocumentId};
use serde::{Deserialize, Serialize};

use crate::{
    CommittedStateBasisRefusal, CommittedStateContributionBasis, CommittedStateSelection, Face,
    FaceBasis, FaceContextBasis, FaceContributionBasis, FaceContributionRole, FaceDisclosure,
    FaceDisclosureLevel, FaceError, FaceFragment, FaceFragmentError, FaceInteractionContext,
    FaceProperty, FacePropertyValue, FaceRelationship, FaceRelationshipKind, FaceRole, FaceSubject,
    FaceText,
};

mod action_resolution;
mod core_projection;
mod inspection;
mod projection;
mod validation;
use core_projection::{append_execution_truth, append_operator_actions};
use projection::append_contribution;
use validation::{validate_contributions, validate_wake};

pub const MAX_FACE_CONTRIBUTIONS: usize = 5;
pub const MAX_FACE_TRANSIENTS: usize = 2;

/// Human names supplied by the owner of the exact Body and checked resident Plots.
/// These change only wording; Body and Plot identities remain in the Face basis,
/// subject identities, and inspectable properties.
#[derive(Debug, Clone, Copy, Default)]
pub struct FaceNames<'a> {
    pub body_name: Option<&'a str>,
    pub resident_plots: &'a [FaceResidentPlotName<'a>],
}

#[derive(Debug, Clone, Copy)]
pub struct FaceResidentPlotName<'a> {
    pub source_document_id: &'a SourceDocumentId,
    pub checked_plot_id: &'a CheckedPlotId,
    pub name: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FaceContext {
    Overview,
    Library,
    ResidentPlot(CheckedPlotId),
    Tutorial(CheckedPlotId),
    Inspection(CheckedPlotId),
}

impl FaceContributionRole {
    fn token(self) -> &'static str {
        match self {
            Self::Foreground => "foreground",
            Self::Tutorial => "tutorial",
            Self::Inspection => "inspection",
            Self::Transient => "transient",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceContribution {
    pub role: FaceContributionRole,
    pub checked_plot_id: CheckedPlotId,
    pub plan_id: PlanId,
    pub active_play_id: ActivePlayId,
    pub face: Box<FaceFragment>,
}

/// The Owner supplies this only after authenticating both terminal Plays and
/// the selected read Host Call. Face checks its shape and current residence;
/// it cannot authenticate a Host from identity strings alone.
#[derive(Clone, Copy)]
pub struct CommittedFaceAdmission<'a> {
    pub basis: &'a CommittedStateContributionBasis,
    pub current_selection: &'a CommittedStateSelection,
}

impl FaceContribution {
    pub fn from_face(role: FaceContributionRole, fragment: FaceFragment) -> Self {
        Self {
            role,
            checked_plot_id: fragment.basis.checked_plot_id.clone(),
            plan_id: fragment.basis.plan_id.clone(),
            active_play_id: fragment.basis.active_play_id.clone(),
            face: Box::new(fragment),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FaceFocus {
    Body,
    Contribution {
        role: FaceContributionRole,
        node_key: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyFace {
    pub context: FaceContext,
    pub focus: FaceFocus,
    pub face: Face,
    pub operator_actions: Vec<FaceOperatorAction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceOperatorAction {
    pub surface_action_id: String,
    pub kind: FaceOperatorActionKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FaceOperatorActionKind {
    Wake,
    Lull,
    OpenOverview,
    OpenLibrary,
    OpenResidentPlot(CheckedPlotId),
    OpenInspection(CheckedPlotId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FaceRefusal {
    InvalidBody,
    InvalidWake,
    MissingCurrentWake,
    UnexpectedWake,
    TooManyContributions,
    TooManyTransients,
    DuplicateRole,
    DuplicatePlay,
    PlotNotResident,
    PlayNotCurrent,
    CommittedStateBasis(CommittedStateBasisRefusal),
    CommittedContributionMismatch,
    InvalidFaceFragment(FaceFragmentError),
    IncompatibleInteractionContext,
    FaceOwnedIdentity(String),
    ContributionIdentityCollision {
        identity: String,
        first: CheckedPlotId,
        second: CheckedPlotId,
    },
    InvalidContext,
    InvalidFocus,
    InvalidFace(FaceError),
    InvalidBodyName,
    InvalidPlotName,
    PlotNameNotResident,
    DuplicatePlotName,
    StaleAction,
    UnknownAction,
    UnavailableAction,
}

impl BodyFace {
    /// Projects Body truth first, then admits optional resident application
    /// contributions only from exact plays in the current wake.
    pub fn project(
        body: &Body,
        wake: Option<&Wake>,
        revision: u64,
        context: FaceContext,
        focus: FaceFocus,
        contributions: Vec<FaceContribution>,
    ) -> Result<Self, FaceRefusal> {
        Self::project_with_names(
            body,
            wake,
            revision,
            context,
            focus,
            contributions,
            FaceNames::default(),
        )
    }

    /// Projects the same exact Face while using names from authoritative Body
    /// biography and checked Plot source when the caller has them available.
    pub fn project_with_names(
        body: &Body,
        wake: Option<&Wake>,
        revision: u64,
        context: FaceContext,
        focus: FaceFocus,
        contributions: Vec<FaceContribution>,
        names: FaceNames<'_>,
    ) -> Result<Self, FaceRefusal> {
        Self::project_with_admission(
            body,
            wake,
            revision,
            context,
            focus,
            contributions,
            names,
            None,
            &[],
        )
    }

    /// Project one Owner-verified, checkpoint-backed contribution while the
    /// Body is lulled. The exact read Play supplies the fragment basis; the
    /// separate committed basis binds its preceding write and selection.
    pub fn project_committed(
        body: &Body,
        revision: u64,
        context: FaceContext,
        focus: FaceFocus,
        contribution: FaceContribution,
        names: FaceNames<'_>,
        admission: CommittedFaceAdmission<'_>,
    ) -> Result<Self, FaceRefusal> {
        Self::project_with_admission(
            body,
            None,
            revision,
            context,
            focus,
            vec![contribution],
            names,
            Some(admission),
            &[],
        )
    }

    #[allow(clippy::too_many_arguments)] // Existing projection fields plus one exact admission.
    fn project_with_admission(
        body: &Body,
        wake: Option<&Wake>,
        revision: u64,
        context: FaceContext,
        focus: FaceFocus,
        mut contributions: Vec<FaceContribution>,
        names: FaceNames<'_>,
        committed: Option<CommittedFaceAdmission<'_>>,
        routes: &[&FaceContributionBasis],
    ) -> Result<Self, FaceRefusal> {
        body.validate().map_err(|_| FaceRefusal::InvalidBody)?;
        validate_wake(body, wake)?;
        validation::validate_names(body, names)?;
        contributions.sort_by(|left, right| {
            (left.role.token(), left.active_play_id.as_str())
                .cmp(&(right.role.token(), right.active_play_id.as_str()))
        });
        validate_contributions(body, wake, &context, &focus, &contributions, committed)?;

        let body_subject = format!("body/{}", body.body_id.as_str());
        let context_subject = format!("{body_subject}/context");
        let library = matches!(context, FaceContext::Library);
        let mut subjects = vec![
            FaceSubject {
                identity: body_subject.clone(),
                role: FaceRole::Body,
                name: names.body_name.unwrap_or("Current body").into(),
            },
            FaceSubject {
                identity: context_subject.clone(),
                role: FaceRole::Region,
                name: if library {
                    "Plots library".into()
                } else {
                    format!("Current {} context", context_label(&context))
                },
            },
        ];
        let mut relationships = vec![FaceRelationship {
            source: body_subject.clone(),
            target: context_subject.clone(),
            kind: FaceRelationshipKind::Contains,
        }];
        let mut composition = Vec::new();
        let mut properties = vec![
            identity_property(&body_subject, "body-id", body.body_id.as_str()),
            FaceProperty {
                subject: body_subject.clone(),
                name: "lifecycle-state".into(),
                value: FacePropertyValue::Text(lifecycle_label(&body.state).into()),
            },
            FaceProperty {
                subject: body_subject.clone(),
                name: "workload-revision".into(),
                value: FacePropertyValue::Count(body.workload_revision),
            },
            FaceProperty {
                subject: context_subject.clone(),
                name: "operator-context".into(),
                value: FacePropertyValue::Text(context_label(&context).into()),
            },
            FaceProperty {
                subject: context_subject.clone(),
                name: "operator-focus".into(),
                value: FacePropertyValue::Text(focus_label(&focus)),
            },
        ];
        if let Some(name) = names.body_name {
            properties.push(FaceProperty {
                subject: body_subject.clone(),
                name: "canonical-name".into(),
                value: FacePropertyValue::Text(name.into()),
            });
        }
        let body_phrase = names
            .body_name
            .map(String::from)
            .unwrap_or_else(|| format!("Body {}", body.body_id.as_str()));
        let resident_phrase = match body.workset.len() {
            0 => "no resident plots".into(),
            1 => "one resident plot".into(),
            count => format!("{count} resident plots"),
        };
        let mut text = vec![FaceText {
            subject: body_subject.clone(),
            text: format!(
                "{} is {} with {}.",
                body_phrase,
                lifecycle_label(&body.state),
                resident_phrase,
            ),
        }];
        let mut actions = Vec::new();
        let mut operator_actions = Vec::new();
        let mut disclosures = vec![
            FaceDisclosure {
                subject: body_subject.clone(),
                level: FaceDisclosureLevel::Primary,
            },
            FaceDisclosure {
                subject: context_subject.clone(),
                level: if library {
                    FaceDisclosureLevel::Primary
                } else {
                    FaceDisclosureLevel::Context
                },
            },
        ];
        let mut temporal_references = Vec::new();
        let mut temporal_facts = Vec::new();

        append_execution_truth(
            wake,
            &body_subject,
            &mut subjects,
            &mut relationships,
            &mut properties,
            &mut disclosures,
        );

        for plot in body.workset.plots() {
            let plot_subject = format!("plot/{}", plot.checked_plot_id.as_str());
            let plot_name = names
                .resident_plots
                .iter()
                .find(|entry| {
                    entry.source_document_id == &plot.source_document_id
                        && entry.checked_plot_id == &plot.checked_plot_id
                })
                .map(|entry| entry.name);
            subjects.push(FaceSubject {
                identity: plot_subject.clone(),
                role: FaceRole::Plot,
                name: plot_name
                    .map(String::from)
                    .unwrap_or_else(|| format!("Resident Plot {}", plot.checked_plot_id.as_str())),
            });
            relationships.push(FaceRelationship {
                source: if library {
                    context_subject.clone()
                } else {
                    body_subject.clone()
                },
                target: plot_subject.clone(),
                kind: FaceRelationshipKind::Contains,
            });
            properties.extend([
                identity_property(
                    &plot_subject,
                    "source-document-id",
                    plot.source_document_id.as_str(),
                ),
                identity_property(
                    &plot_subject,
                    "checked-plot-id",
                    plot.checked_plot_id.as_str(),
                ),
                FaceProperty {
                    subject: plot_subject.clone(),
                    name: "workload-membership".into(),
                    value: FacePropertyValue::Text("resident".into()),
                },
            ]);
            disclosures.push(FaceDisclosure {
                subject: plot_subject,
                level: if library {
                    FaceDisclosureLevel::Primary
                } else {
                    FaceDisclosureLevel::Context
                },
            });
        }

        append_operator_actions(
            body,
            &contributions,
            routes,
            &body_subject,
            &mut actions,
            &mut operator_actions,
        );

        for (index, contribution) in contributions.iter().enumerate() {
            append_contribution(
                index,
                contribution,
                &context_subject,
                &mut subjects,
                &mut relationships,
                &mut composition,
                &mut properties,
                &mut text,
                &mut actions,
                &mut disclosures,
                &mut temporal_references,
                &mut temporal_facts,
            );
        }

        let mut sign_ids = body.sign_ids.clone();
        if let Some(wake) = wake {
            sign_ids.extend(wake.sign_ids.iter().cloned());
        }
        if let Some(admission) = committed {
            sign_ids.extend([
                admission.basis.write.terminal_sign_id.clone(),
                admission.basis.read.terminal_sign_id.clone(),
            ]);
        }
        sign_ids.sort();
        sign_ids.dedup();
        let mut face = Face::new_with_semantics(
            revision,
            FaceBasis {
                body_id: Some(body.body_id.clone()),
                wake_id: wake.map(|value| value.wake_id.clone()),
                source_document_id: None,
                checked_plot_id: None,
                expanded_plot_id: None,
                plan_id: None,
                active_play_id: None,
                sign_ids,
            },
            subjects,
            relationships,
            properties,
            text,
            actions,
            disclosures,
        )
        .map_err(FaceRefusal::InvalidFace)?;
        face.temporal_references = temporal_references;
        face.temporal_facts = temporal_facts;
        face.composition = composition;
        let face = face
            .with_interaction_context(FaceInteractionContext {
                identity: interaction_context_identity(&context, &focus),
                basis: vec![FaceContextBasis {
                    source: body_subject,
                    relationship: FaceRelationshipKind::Contains,
                    target: context_subject,
                }],
            })
            .map_err(FaceRefusal::InvalidFace)?;
        Ok(Self {
            context,
            focus,
            face,
            operator_actions,
        })
    }
}

fn identity_property(subject: &str, name: &str, value: &str) -> FaceProperty {
    FaceProperty {
        subject: subject.into(),
        name: name.into(),
        value: FacePropertyValue::Identity(value.into()),
    }
}

fn lifecycle_label(state: &BodyState) -> &'static str {
    match state {
        BodyState::Lulled => "lulled",
        BodyState::Awake { .. } => "awake",
        BodyState::Fulfilled { .. } => "fulfilled",
    }
}

fn context_label(context: &FaceContext) -> &'static str {
    match context {
        FaceContext::Overview => "overview",
        FaceContext::Library => "library",
        FaceContext::ResidentPlot(_) => "resident-plot",
        FaceContext::Tutorial(_) => "tutorial",
        FaceContext::Inspection(_) => "inspection",
    }
}

fn focus_label(focus: &FaceFocus) -> String {
    match focus {
        FaceFocus::Body => "body".into(),
        FaceFocus::Contribution { role, node_key } => node_key.as_ref().map_or_else(
            || format!("contribution/{}", role.token()),
            |key| format!("contribution/{}/node/{key}", role.token()),
        ),
    }
}

pub(super) fn interaction_context_identity(context: &FaceContext, focus: &FaceFocus) -> String {
    let context = match context {
        FaceContext::Overview => "overview".into(),
        FaceContext::Library => "library".into(),
        FaceContext::ResidentPlot(plot) => format!("resident-plot/{}", plot.as_str()),
        FaceContext::Tutorial(plot) => format!("tutorial/{}", plot.as_str()),
        FaceContext::Inspection(plot) => format!("inspection/{}", plot.as_str()),
    };
    format!("face/context/{context}/focus/{}", focus_label(focus))
}
