//! Keep the ordinary view focused on current human wording and usable controls.
//! The exact Face reader remains available in Details, including relationships,
//! properties, unavailable actions, input contracts, and provenance.
use super::*;
#[path = "document/weather.rs"]
mod weather;
use alloc::{format, string::String};
use conduit_face::{
    FaceActionAvailability, FaceDisclosureLevel, FacePropertyValue, FaceRole,
    FaceUtteranceProvenance as Provenance, plan_face_utterances, readable_finite_text_choices,
};

pub(super) struct Item {
    pub text: String,
    pub plot: Option<core::num::NonZeroU8>,
    pub part: layout::NativePart,
    pub role: GraphicsTextRole,
    pub paint: GraphicsPaintRole,
    pub control: Option<FaceControl>,
    pub indent: u8,
    pub subject_index: Option<usize>,
    pub region: Option<u8>,
    pub region_order: Option<usize>,
    pub checkbox: Option<bool>,
    pub icon: Option<conduit_face::FaceIconKey>,
}

fn item(text: String, role: GraphicsTextRole) -> Item {
    Item {
        text,
        plot: None,
        part: layout::NativePart::Content,
        role,
        paint: GraphicsPaintRole::Foreground,
        control: None,
        indent: 0,
        subject_index: None,
        region: None,
        region_order: None,
        checkbox: None,
        icon: None,
    }
}

/// A complete admitted encounter heading already names this exact Body.
/// Keep all source text, values, actions and Details; remove only its second
/// primary heading. Ambiguous or unfit names have no such header association.
pub(super) fn omit_encounter_heading(
    primary: &mut Vec<Item>,
    face: &Face,
    chrome: &chrome::Chrome,
    scale: u16,
) {
    let Some(body) = chrome.named_body(face, scale) else {
        return;
    };
    primary.retain(|item| {
        !(item.part == layout::NativePart::Content
            && item.role == GraphicsTextRole::Title
            && item.control.is_none()
            && item.text == body.name
            && item
                .subject_index
                .and_then(|index| face.subjects.get(index))
                .is_some_and(|subject| subject.identity == body.identity))
    });
}

pub(super) fn prepare(
    face: &Face,
    interaction_admitted: bool,
) -> Result<(Vec<Item>, Vec<Item>), FaceSceneError> {
    prepare_for_viewer(face, interaction_admitted, None)
}
pub(super) fn prepare_for_viewer(
    face: &Face,
    interaction_admitted: bool,
    preferred: Option<conduit_core::Unit>,
) -> Result<(Vec<Item>, Vec<Item>), FaceSceneError> {
    prepare_reader(face, interaction_admitted, preferred, None)
}

pub(super) fn prepare_reader(
    face: &Face,
    interaction_admitted: bool,
    preferred: Option<conduit_core::Unit>,
    cover_property: Option<usize>,
) -> Result<(Vec<Item>, Vec<Item>), FaceSceneError> {
    let plan = plan_face_utterances(face).map_err(|_| FaceSceneError::DocumentBound)?;
    let cover_subject = cover_property.map(|index| face.properties[index].subject.as_str());
    let cover_parent = cover_subject.and_then(|image| {
        let contains = |relation: &&conduit_face::FaceRelationship| {
            relation.kind == conduit_face::FaceRelationshipKind::Contains
        };
        face.relationships
            .iter()
            .filter(contains)
            .find(|relation| relation.target == image)
            .filter(|parent| {
                face.relationships
                    .iter()
                    .filter(contains)
                    .all(|relation| relation.source != parent.source || relation.target == image)
            })
            .and_then(|parent| {
                face.subjects.iter().find(|subject| {
                    subject.identity == parent.source
                        && matches!(subject.role, FaceRole::Document | FaceRole::Region)
                })
            })
            .map(|subject| subject.identity.as_str())
    });
    let cover_group =
        cover_parent.and_then(|parent| {
            face.composition
                .iter()
                .find(|relation| {
                    relation.source == parent
                        && relation.kind == conduit_face::FaceCompositionKind::Subordinate
                })
                .map(|relation| relation.target.as_str())
                .filter(|group| {
                    face.subjects.iter().any(|subject| {
                        subject.identity == *group && subject.role == FaceRole::Document
                    }) && face.composition.iter().any(|relation| {
                        relation.target == *group
                            && relation.kind == conduit_face::FaceCompositionKind::Associate
                    }) && !face.text.iter().any(|text| text.subject == *group)
                })
        });
    let mut primary = Vec::new();
    let mut details = Vec::with_capacity(plan.clauses.len());
    for (index, subject) in face.subjects.iter().enumerate().filter(|(_, subject)| {
        matches!(
            subject.role,
            FaceRole::Gear | FaceRole::Port | FaceRole::Cord
        )
    }) {
        let mut identity = item(
            format!("{:?} identity: {}", subject.role, subject.identity),
            GraphicsTextRole::Body,
        );
        identity.subject_index = Some(index);
        details.push(identity);
        let mut name = item(format!("Name: {}", subject.name), GraphicsTextRole::Body);
        name.subject_index = Some(index);
        details.push(name);
        if subject.role == FaceRole::Cord {
            let mut endpoints = item(
                super::ports::cord_summary(face, subject),
                GraphicsTextRole::Body,
            );
            endpoints.subject_index = Some(index);
            details.push(endpoints);
            for relation in face.relationships.iter().filter(|relation| {
                relation.source == subject.identity
                    && relation.kind == conduit_face::FaceRelationshipKind::Connects
            }) {
                let mut endpoint = item(
                    format!("{} connects {}", subject.identity, relation.target),
                    GraphicsTextRole::Body,
                );
                endpoint.subject_index = Some(index);
                details.push(endpoint);
            }
        }
    }
    for clause in &plan.clauses {
        let detail_role = match &clause.provenance {
            Provenance::Property(value) => match &face
                .properties
                .get(*value.index() as usize)
                .ok_or(FaceSceneError::InvalidFace)?
                .value
            {
                FacePropertyValue::Identity(_) => GraphicsTextRole::Code,
                _ => GraphicsTextRole::Body,
            },
            _ => GraphicsTextRole::Body,
        };
        let mut detail = item(clause.text.clone(), detail_role);
        if let Provenance::Subject(value) = &clause.provenance {
            let subject = face
                .subjects
                .iter()
                .find(|subject| subject.identity.as_str() == value.identity())
                .ok_or(FaceSceneError::InvalidFace)?;
            detail.icon = super::semantic_icons::for_role(&subject.role);
        }
        let action_name = match &clause.provenance {
            Provenance::Action(value) => Some((value.identity(), None)),
            Provenance::ActionArgument(value) => {
                Some((value.action_identity(), Some(value.argument_name())))
            }
            _ => None,
        };
        if let Some((name, argument_name)) = action_name {
            detail.part = layout::NativePart::Control;
            let (index, action) = face
                .actions
                .iter()
                .enumerate()
                .find(|(_, action)| &action.identity == name)
                .ok_or(FaceSceneError::InvalidFace)?;
            if argument_name.is_none() {
                detail.icon = super::semantic_icons::for_intent(&action.intent);
            }
            detail.control = interaction_admitted.then_some(FaceControl {
                action: index,
                argument: argument_name
                    .map(|name| {
                        action
                            .arguments
                            .iter()
                            .position(|argument| &argument.name == name)
                            .ok_or(FaceSceneError::InvalidFace)
                    })
                    .transpose()?,
            });
            detail.paint = if interaction_admitted && action.availability.is_available() {
                GraphicsPaintRole::Accent
            } else {
                GraphicsPaintRole::Muted
            };
        }
        details.push(detail);
        let Provenance::Subject(provenance) = &clause.provenance else {
            continue;
        };
        let subject = face
            .subjects
            .iter()
            .find(|subject| subject.identity.as_str() == provenance.identity())
            .ok_or(FaceSceneError::InvalidFace)?;
        if [cover_subject, cover_parent, cover_group].contains(&Some(subject.identity.as_str()))
            && !face
                .actions
                .iter()
                .any(|action| action.target == subject.identity)
        {
            continue;
        }
        if face.disclosures.iter().any(|disclosure| {
            disclosure.subject == subject.identity
                && (matches!(
                    disclosure.level,
                    FaceDisclosureLevel::CurrentAction
                        | FaceDisclosureLevel::SelectedDetail
                        | FaceDisclosureLevel::ExactProvenance
                ) || (disclosure.level == FaceDisclosureLevel::Context
                    && !matches!(subject.role, FaceRole::Collection | FaceRole::Document)))
        }) {
            continue;
        }
        let role = match subject.role {
            FaceRole::Document | FaceRole::Body | FaceRole::Host => GraphicsTextRole::Title,
            FaceRole::Region | FaceRole::Collection | FaceRole::Info => GraphicsTextRole::Heading,
            FaceRole::Status => GraphicsTextRole::Status,
            FaceRole::Diagnostic => GraphicsTextRole::Warning,
            _ => GraphicsTextRole::Label,
        };
        // Contains is Face truth. Its visual indentation is Mask geometry;
        // unknown semantic roles remain named subjects, never dropped.
        let mut depth = 0u8;
        let mut ancestor = subject.identity.as_str();
        while depth < 2 {
            let Some(parent) = face.relationships.iter().find(|relation| {
                relation.target == ancestor
                    && matches!(relation.kind, conduit_face::FaceRelationshipKind::Contains)
            }) else {
                break;
            };
            depth += 1;
            ancestor = &parent.source;
        }
        let mut append = |mut item: Item| {
            item.indent = depth;
            item.subject_index = face
                .subjects
                .iter()
                .position(|candidate| candidate.identity == subject.identity);
            primary.push(item);
        };
        let name = if subject.role == FaceRole::Item {
            face.properties
                .iter()
                .find(|property| {
                    property.subject == subject.identity && property.name == "complete"
                })
                .and_then(|property| match &property.value {
                    FacePropertyValue::Flag(complete) => Some(*complete),
                    _ => None,
                })
                // Completion is a fact, independent of Boolean input bindings.
                .map(|complete| {
                    format!(
                        "{} · {}",
                        if complete { "Complete" } else { "Incomplete" },
                        subject.name
                    )
                })
                .unwrap_or_else(|| subject.name.clone())
        } else {
            subject.name.clone()
        };
        let mut heading = item(name, role);
        heading.icon = super::semantic_icons::for_role(&subject.role);
        heading.paint = match subject.role {
            FaceRole::Diagnostic => GraphicsPaintRole::Warning,
            FaceRole::Status => GraphicsPaintRole::Foreground,
            FaceRole::Region | FaceRole::Collection => GraphicsPaintRole::Accent,
            _ => GraphicsPaintRole::Foreground,
        };
        // An exactly associated field/checkbox row already carries this
        // subject's name. Keep the complete named subject in Details without
        // displaying a second primary expression of that same name.
        let named_control = face.actions.iter().enumerate().any(|(index, action)| {
            action.target == subject.identity
                && (super::text_field::current(face, index).is_some()
                    || (heading.text == subject.name
                        && super::boolean_choice::selected(face, index).is_some()))
        });
        if !named_control {
            append(heading);
        }
        // The source-supplied Body status follows its name. This presents the
        // owner's exact wording; the Mask derives no lifecycle fact.
        let summary = weather::summary(face, subject, preferred);
        let localized = summary.is_some();
        if let Some(text) = summary {
            append(item(text, GraphicsTextRole::Body));
            if let Some(source) = weather::text_fact(face, subject, "attribution") {
                append(item(
                    format!("Weather source: {source}."),
                    GraphicsTextRole::Body,
                ));
            }
        } else {
            for text in face
                .text
                .iter()
                .filter(|text| text.subject == subject.identity)
            {
                append(item(
                    text.text.clone(),
                    if subject.role == FaceRole::Body {
                        GraphicsTextRole::Status
                    } else {
                        GraphicsTextRole::Body
                    },
                ));
            }
        }
        // Typed values are portable human content, unlike technical properties.
        // Use the canonical formatter; no domain names, unit inference or local
        // sensor cache belongs here. Exactly associated editable current values
        // already have their field row and must not be duplicated.
        for property in face.properties.iter().filter(|property| {
            property.subject == subject.identity
                && !(named_control
                    && subject.role == FaceRole::TextEntry
                    && property.name == "current-value")
        }) {
            if localized && property.name == "temperature" {
                continue;
            }
            if let FacePropertyValue::TypedValue { contract, bytes } = &property.value {
                if cover_subject.is_some()
                    && conduit_core::primitive_info_kind(contract.value_kind.as_str()).is_none()
                    && face
                        .text
                        .iter()
                        .any(|text| text.subject == subject.identity)
                {
                    continue;
                }
                let value = conduit_face::display_typed_value(contract, bytes);
                if subject.role == FaceRole::Info {
                    append(item(property.name.clone(), GraphicsTextRole::Label));
                    append(item(value, GraphicsTextRole::Value));
                } else {
                    append(item(
                        format!("{}: {}", property.name, value),
                        GraphicsTextRole::Body,
                    ));
                }
            }
        }
        // Contains already determines indentation. Face text and canonical typed
        // values supply primary wording; technical relationships and untyped
        // properties remain inspectable in Details.
        // Action order comes from the Face, never an application-name convention.
        for clause in &plan.clauses {
            let Provenance::Action(provenance) = &clause.provenance else {
                continue;
            };
            let (index, action) = face
                .actions
                .iter()
                .enumerate()
                .find(|(_, action)| action.identity.as_str() == provenance.identity())
                .ok_or(FaceSceneError::InvalidFace)?;
            if action.target != subject.identity {
                continue;
            }
            let available = action.availability.is_available();
            let checkbox = super::boolean_choice::selected(face, index);
            let label = if checkbox.is_some() {
                &subject.name
            } else {
                &action.name
            };
            let paint = if interaction_admitted && available {
                GraphicsPaintRole::Accent
            } else {
                GraphicsPaintRole::Muted
            };
            append(Item {
                plot: None,
                part: layout::NativePart::Control,
                text: match &action.availability {
                    FaceActionAvailability::Unavailable {
                        reason_code,
                        explanation,
                    } => format!("{} · Unavailable: {} ({})", label, explanation, reason_code),
                    FaceActionAvailability::Refused {
                        reason_code,
                        explanation,
                    } => format!("{} · Refused: {} ({})", label, explanation, reason_code),
                    FaceActionAvailability::Available if !interaction_admitted => {
                        format!("{} · View only on this host", label)
                    }
                    FaceActionAvailability::Available => label.clone(),
                },
                role: if action.disclosure == FaceDisclosureLevel::Primary {
                    GraphicsTextRole::Heading
                } else {
                    GraphicsTextRole::Action
                },
                paint,
                control: interaction_admitted.then_some(FaceControl {
                    action: index,
                    argument: None,
                }),
                indent: 0,
                subject_index: None,
                region: None,
                region_order: None,
                checkbox,
                icon: if checkbox.is_none() {
                    super::semantic_icons::for_intent(&action.intent)
                } else {
                    None
                },
            });
            if !available && super::text_field::current(face, index).is_none() {
                continue;
            }
            for (argument_index, argument) in action.arguments.iter().enumerate() {
                if checkbox.is_some() {
                    continue;
                }
                let hint = argument_hint(argument);
                append(Item {
                    plot: None,
                    part: layout::NativePart::Control,
                    text: super::text_field::current(face, index).map_or_else(
                        || {
                            format!(
                                "{} · {}",
                                argument.value_name,
                                if argument_index == 0
                                    && super::text_field::choices(face, index).is_some()
                                {
                                    "Left/Right choose"
                                } else {
                                    &hint
                                }
                            )
                        },
                        |value| {
                            let current = format!(
                                "{}: {}",
                                subject.name,
                                if value.is_empty() { "(empty)" } else { value }
                            );
                            if !interaction_admitted || !available {
                                return current;
                            }
                            format!(
                                "{} · {}",
                                current,
                                if super::text_field::choices(face, index).is_some() {
                                    "Left/Right choose"
                                } else {
                                    "Type to replace"
                                }
                            )
                        },
                    ),
                    role: GraphicsTextRole::Label,
                    paint,
                    control: (interaction_admitted && available).then_some(FaceControl {
                        action: index,
                        argument: Some(argument_index),
                    }),
                    indent: 0,
                    subject_index: None,
                    region: None,
                    region_order: None,
                    checkbox: None,
                    icon: None,
                });
            }
        }
    }
    Ok((primary, details))
}

pub(super) fn weather_overlay(
    face: &Face,
    subject: &conduit_face::FaceSubject,
    preferred: Option<conduit_core::Unit>,
) -> Option<String> {
    weather::overlay(face, subject, preferred)
}

fn argument_hint(argument: &conduit_face::FaceActionArgument) -> String {
    if argument.contract.value_kind.as_str() == "value/bool" {
        return match (
            argument.contract.validate(&[0]).is_ok(),
            argument.contract.validate(&[1]).is_ok(),
        ) {
            (true, true) => "false or true",
            (true, false) => "false",
            (false, true) => "true",
            (false, false) => "No admitted Boolean value",
        }
        .into();
    }
    readable_finite_text_choices(&argument.contract).map_or_else(
        || "Enter a value".into(),
        |choices| format!("Choose {}", choices.join(", ")),
    )
}

#[cfg(test)]
#[path = "typed_value_tests.rs"]
mod typed_value_tests;

/// A noninteractive ordinary plot row; source wording remains in adjacent rows.
pub(super) fn plot_item(subject_index: usize, plot: Option<core::num::NonZeroU8>) -> Item {
    let mut result = item("Quantity observations".into(), GraphicsTextRole::Body);
    result.subject_index = Some(subject_index);
    result.plot = plot;
    result
}
