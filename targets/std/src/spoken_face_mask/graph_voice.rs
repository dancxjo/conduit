//! Spoken wording for graph projections. Keep exact source provenance on
//! every clause. Linear output and explicit exact speech use full wording.
use conduit_face::{
    Face, FacePropertyValue, FaceRelationshipKind, FaceRole, FaceSubject, FaceUtteranceClause,
    FaceUtteranceProvenance,
};

pub(super) fn wording(face: &Face, clause: &FaceUtteranceClause, exact: &str) -> String {
    let find = |identity: &str| face.subjects.iter().find(|item| item.identity == identity);
    match &clause.provenance {
        FaceUtteranceProvenance::Subject(source) => {
            if let Some(subject) = find(source.identity()) {
                let name = graph_name(subject);
                return match subject.role {
                    FaceRole::Gear => format!("{name} Gear."),
                    FaceRole::Port => format!("{name} Port."),
                    _ => format!("{name}."),
                };
            }
        }
        FaceUtteranceProvenance::Relationship(source) => {
            if let Some(relation) = face.relationships.get(*source.index() as usize) {
                if let (Some(from), Some(to)) = (find(&relation.source), find(&relation.target)) {
                    let verb = match &relation.kind {
                        FaceRelationshipKind::Contains => "contains",
                        FaceRelationshipKind::Connects => "connects to",
                        FaceRelationshipKind::Describes => "describes",
                        FaceRelationshipKind::Realizes => "realizes",
                        FaceRelationshipKind::Observes => "observes",
                        FaceRelationshipKind::Semantic(_) => return exact.into(),
                    };
                    return format!("{} {verb} {}.", graph_name(from), graph_name(to));
                }
            }
        }
        FaceUtteranceProvenance::Property(source) => {
            if let Some(property) = face.properties.get(*source.index() as usize) {
                let label = readable(&property.name);
                if let FacePropertyValue::Identity(value) = &property.value {
                    return if contains_identifier(value) {
                        format!("See exact facts for {label}.")
                    } else {
                        format!("{label}. {}.", readable(value))
                    };
                }
                if let FacePropertyValue::Text(value) = &property.value {
                    let value = if contains_identifier(value) {
                        "available in exact facts".into()
                    } else {
                        readable(value)
                    };
                    return format!("{label}. {value}.");
                }
            }
        }
        _ => {}
    }
    exact.to_owned()
}

fn graph_name(subject: &FaceSubject) -> String {
    let name = subject.name.split(" · ").next().unwrap_or(&subject.name);
    let name = match subject.role {
        FaceRole::Gear => name
            .split(" Gear")
            .next()
            .and_then(|path| path.rsplit('/').next())
            .unwrap_or(name),
        _ => name,
    };
    let name = match name.rsplit_once('-') {
        Some((label, suffix))
            if suffix.len() >= 12 && suffix.bytes().all(|c| c.is_ascii_hexdigit()) =>
        {
            label
        }
        _ => name,
    };
    if contains_identifier(name) {
        return match subject.role {
            FaceRole::Gear | FaceRole::Port => "Unnamed".into(),
            FaceRole::Cord => "Cord".into(),
            _ => "Graph subject".into(),
        };
    }
    readable(name)
}

fn readable(value: &str) -> String {
    value.replace(['-', '_', '/'], " ")
}

fn contains_identifier(value: &str) -> bool {
    let runs = value.split(|character: char| !character.is_ascii_hexdigit());
    if runs.clone().any(|part| part.len() >= 16) {
        return true;
    }
    value
        .split(|character: char| !(character.is_ascii_hexdigit() || character == '-'))
        .any(|part| {
            let mut groups = part.split('-');
            [8, 4, 4, 4, 12]
                .into_iter()
                .all(|length| groups.next().is_some_and(|group| group.len() == length))
                && groups.next().is_none()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_face::{FaceBasis, FaceProperty};

    #[test]
    fn spoken_graph_uses_the_gear_name_without_reading_opaque_source_ids() {
        let uuid = "15326245-b818-4408-9b69-9db248df192a";
        let digest = "93b843f9a4c23a24383d20d42da7a6cbf7d76c1242803d9720dcb7f38164f175";
        let gear = FaceSubject {
            identity: "gear/ambient/cadence".into(),
            role: FaceRole::Gear,
            name: "ambient/cadence Gear · time/every".into(),
        };
        let face = Face::new(
            1,
            FaceBasis {
                body_id: None,
                wake_id: None,
                source_document_id: None,
                checked_plot_id: None,
                expanded_plot_id: None,
                plan_id: None,
                active_play_id: None,
                sign_ids: vec![],
            },
            vec![gear.clone()],
            vec![],
            ["trace", "profile"]
                .into_iter()
                .zip([uuid, digest])
                .map(|(name, value)| FaceProperty {
                    subject: gear.identity.clone(),
                    name: name.into(),
                    value: FacePropertyValue::Identity(value.into()),
                })
                .collect(),
            vec![],
        )
        .unwrap();
        let plan = conduit_face::plan_face_utterances(&face).unwrap();
        assert!(plan.clauses.iter().any(|clause| clause.text.contains(uuid)));
        assert!(plan
            .clauses
            .iter()
            .any(|clause| clause.text.contains(digest)));
        let spoken: Vec<_> = plan
            .clauses
            .iter()
            .map(|clause| wording(&face, clause, &clause.text))
            .collect();
        assert!(spoken.iter().any(|line| line == "cadence Gear."));
        assert!(spoken
            .iter()
            .any(|line| line == "See exact facts for trace."));
        assert!(spoken
            .iter()
            .all(|line| !line.contains(uuid) && !line.contains(digest)));
    }
}
