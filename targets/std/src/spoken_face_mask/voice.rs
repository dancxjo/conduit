use super::*;
use conduit_core::ValueConstraint;
use conduit_face::readable_finite_text_choices;

/// The same bounded mechanical wording used by the interactive reader,
/// available to an ordinary direct spoken Mask before it has produced a Show.
/// This does not acknowledge speech, create a Show, or grant a Host effect.
pub fn mechanical_face_clauses(face: &Face) -> Result<Vec<String>, SpokenFaceRefusal> {
    let cursor = FaceReadingCursor::new(face).map_err(reading_refusal)?;
    voice_clauses(face, cursor.plan())
}

/// The short first encounter for an artifact-output spoken Mask. The complete
/// provenanced reading remains available through the interactive reader.
pub fn primary_face_clauses(face: &Face) -> Result<Vec<String>, SpokenFaceRefusal> {
    Ok(super::select_spoken_outline(face)?.clauses)
}

/// Keep the common Face's reading order and exact provenance; only the spoken
/// phrasing changes. Unknown semantic roles remain readable as their human
/// leaf name, while the full identity stays inspectable in the Face.
pub(super) fn voice_clauses(
    face: &Face,
    plan: &FaceUtterancePlan,
) -> Result<Vec<String>, SpokenFaceRefusal> {
    const MAX_VOICED_CLAUSE_BYTES: usize = 4_096;
    const MAX_VOICED_VIEW_BYTES: usize = 2 * 1024 * 1024;
    let mut voiced = Vec::with_capacity(plan.clauses.len());
    let mut bytes = 0usize;
    for clause in &plan.clauses {
        let text = voice_clause(face, clause);
        bytes = bytes
            .checked_add(text.len() + 1)
            .ok_or(SpokenFaceRefusal::VoiceBound)?;
        if text.is_empty() || text.len() > MAX_VOICED_CLAUSE_BYTES || bytes > MAX_VOICED_VIEW_BYTES
        {
            return Err(SpokenFaceRefusal::VoiceBound);
        }
        voiced.push(text);
    }
    Ok(voiced)
}

fn voice_clause(face: &Face, clause: &FaceUtteranceClause) -> String {
    match &clause.provenance {
        FaceUtteranceProvenance::Subject(source) => {
            let Some(subject) = face
                .subjects
                .iter()
                .find(|item| item.identity == *source.identity())
            else {
                return clause.text.clone();
            };
            format!("{}, {}.", subject.name, spoken_role(&subject.role))
        }
        FaceUtteranceProvenance::Relationship(source) => {
            let Some(relationship) = face.relationships.get(*source.index() as usize) else {
                return clause.text.clone();
            };
            let name = |id: &str| {
                face.subjects
                    .iter()
                    .find(|item| item.identity == id)
                    .map(|item| item.name.as_str())
            };
            let (Some(from), Some(to)) = (name(&relationship.source), name(&relationship.target))
            else {
                return clause.text.clone();
            };
            match &relationship.kind {
                FaceRelationshipKind::Contains => format!("{from} contains {to}."),
                FaceRelationshipKind::Connects => format!("{from} connects to {to}."),
                FaceRelationshipKind::Describes => format!("{from} describes {to}."),
                FaceRelationshipKind::Realizes => format!("{from} realizes {to}."),
                FaceRelationshipKind::Observes => format!("{from} observes {to}."),
                FaceRelationshipKind::Semantic(id) => {
                    format!("{from}: {}: {to}.", human_leaf(id.as_str()))
                }
            }
        }
        FaceUtteranceProvenance::Property(source) => {
            let Some(property) = face.properties.get(*source.index() as usize) else {
                return clause.text.clone();
            };
            let name = face
                .subjects
                .iter()
                .find(|item| item.identity == property.subject)
                .map(|item| item.name.as_str())
                .unwrap_or("This item");
            match &property.value {
                FacePropertyValue::Text(value) => {
                    format!("{name}, {}: {value}.", property.name)
                }
                FacePropertyValue::Count(value) => {
                    format!("{name}, {}: {value}.", property.name)
                }
                FacePropertyValue::Signed(value) => {
                    format!("{name}, {}: {value}.", property.name)
                }
                FacePropertyValue::Flag(value) => format!(
                    "{name}, {}: {}.",
                    property.name,
                    if *value { "yes" } else { "no" }
                ),
                _ => clause.text.clone(),
            }
        }
        FaceUtteranceProvenance::Action(source) => {
            let Some(action) = face
                .actions
                .iter()
                .find(|item| item.identity == *source.identity())
            else {
                return clause.text.clone();
            };
            let target = face
                .subjects
                .iter()
                .find(|item| item.identity == action.target)
                .map(|item| item.name.as_str())
                .unwrap_or("this item");
            match &action.availability {
                FaceActionAvailability::Available => {
                    format!("{}. For {target}. Available.", action.name)
                }
                FaceActionAvailability::Unavailable { explanation, .. } => {
                    format!("{}. For {target}. Unavailable: {explanation}", action.name)
                }
                FaceActionAvailability::Refused { explanation, .. } => {
                    format!("{}. For {target}. Refused: {explanation}", action.name)
                }
            }
        }
        FaceUtteranceProvenance::ActionArgument(source) => {
            let Some(action) = face
                .actions
                .iter()
                .find(|item| item.identity == *source.action_identity())
            else {
                return clause.text.clone();
            };
            let Some(argument) = action
                .arguments
                .iter()
                .find(|item| item.name == *source.argument_name())
            else {
                return clause.text.clone();
            };
            match (
                argument.contract.value_kind.as_str(),
                argument.contract.constraints.as_slice(),
            ) {
                (UTF8_TEXT_VALUE_KIND, [ValueConstraint::ByteLength { minimum, maximum }]) => {
                    format!(
                        "{}. Enter {minimum} to {maximum} UTF-8 bytes with edit {}, then activate {}.",
                        argument.value_name, argument.name, action.name
                    )
                }
                ("value/bool", _) => format!(
                    "{}. Choose true or false with edit {}, then activate {}.",
                    argument.value_name, argument.name, action.name
                ),
                (UTF8_TEXT_VALUE_KIND, _) => readable_finite_text_choices(&argument.contract)
                    .map_or_else(
                        || {
                            format!(
                                "{} Use edit {} to enter a valid value, then activate {}.",
                                clause.text, argument.name, action.name
                            )
                        },
                        |choices| {
                            format!(
                                "{}. Choose one of: {}. Enter it with edit {}, then activate {}.",
                                argument.value_name,
                                choices.join(", "),
                                argument.name,
                                action.name
                            )
                        },
                    ),
                _ => clause.text.clone(),
            }
        }
        FaceUtteranceProvenance::Text(_) => clause.text.clone(),
        _ => clause.text.clone(),
    }
}

fn spoken_role(role: &FaceRole) -> String {
    match role {
        FaceRole::Semantic(id) => human_leaf(id.as_str()),
        FaceRole::TextEntry => "text entry".into(),
        FaceRole::Info => "information".into(),
        FaceRole::Status => "status".into(),
        FaceRole::Region => "region".into(),
        FaceRole::Collection => "collection".into(),
        FaceRole::Item => "item".into(),
        FaceRole::Action => "action".into(),
        other => format!("{other:?}").to_lowercase(),
    }
}

fn human_leaf(identity: &str) -> String {
    identity
        .rsplit('/')
        .next()
        .unwrap_or(identity)
        .replace(['-', '_'], " ")
}

/// Only the selected civil clock's local-time property supplies the minute.
pub(super) fn civil_minute(face: &Face, clause: &FaceUtteranceClause) -> String {
    use chrono::{NaiveTime, Timelike};
    let time = property_text(face, clause, "local-time", None)
        .and_then(|value| NaiveTime::parse_from_str(value, "%H:%M:%S").ok());
    match time {
        Some(time) => {
            let (pm, hour) = time.hour12();
            format!(
                "It is {hour}:{:02} {}.",
                time.minute(),
                if pm { "PM" } else { "AM" }
            )
        }
        None => "The current time is unavailable.".into(),
    }
}

pub(super) fn body_name(face: &Face, clause: &FaceUtteranceClause) -> String {
    let name = face.basis.body_id.as_ref().and_then(|body| {
        let subject = format!("body/{}", body.as_str());
        property_text(face, clause, "canonical-name", Some(&subject))
    });
    match name {
        Some(name) => format!("My name is {name}."),
        None => "My name is unavailable.".into(),
    }
}

pub(super) fn body_activity(face: &Face, clause: &FaceUtteranceClause) -> &'static str {
    use conduit_face::FaceRelationshipKind;

    let Some(body) = &face.basis.body_id else {
        return "My current activity is unavailable.";
    };
    let subject = format!("body/{}", body.as_str());
    match property_text(face, clause, "lifecycle-state", Some(&subject)) {
        Some("awake")
            if face.relationships.iter().any(|relation| {
                relation.source == subject
                    && relation.kind == FaceRelationshipKind::Contains
                    && face.subjects.iter().any(|plan| {
                        plan.identity == relation.target && plan.role == FaceRole::Plan
                    })
                    && face.properties.iter().any(|property| {
                        property.subject == relation.target
                            && property.name == "wake-plan-state"
                            && matches!(&property.value, FacePropertyValue::Text(state) if state == "Playing")
                    })
            }) =>
        {
            "I'm running my current plots."
        }
        Some("awake") => "I'm awake, with no active play.",
        Some("lulled") => "I'm resting.",
        _ => "My current activity is unavailable.",
    }
}

fn property_text<'a>(
    face: &'a Face,
    clause: &FaceUtteranceClause,
    property_name: &str,
    subject: Option<&str>,
) -> Option<&'a str> {
    let FaceUtteranceProvenance::Property(source) = &clause.provenance else {
        return None;
    };
    let property = face.properties.get(*source.index() as usize)?;
    if property.name != property_name || subject.is_some_and(|subject| property.subject != subject)
    {
        return None;
    }
    match &property.value {
        FacePropertyValue::Text(value) => Some(value),
        _ => None,
    }
}
