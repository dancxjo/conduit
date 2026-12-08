//! Commands that select an exact Patchbay projection for text or speech.
use conduit_face::{Face, FaceDepth, FacePropertyValue, FaceRole};
use conduit_std_host::spoken_face_mask::{ProjectionSpeech, ReaderCommand, ReaderProjection};
use patchbay_application::PatchbayNavigationProjection;

pub(super) fn parse(line: &str, face: &Face) -> Option<Result<ReaderCommand, &'static str>> {
    let (subject, speech) = match line {
        "read graph" => (None, ProjectionSpeech::Graph),
        "read exact graph" => (None, ProjectionSpeech::Exact),
        _ => {
            if let Some(subject) = line.strip_prefix("inspect exact graph ") {
                (Some(subject), ProjectionSpeech::Exact)
            } else {
                (
                    Some(line.strip_prefix("inspect graph ")?),
                    ProjectionSpeech::Graph,
                )
            }
        }
    };
    Some(read_graph(face, subject, speech))
}

fn read_graph(
    face: &Face,
    subject: Option<&str>,
    speech: ProjectionSpeech,
) -> Result<ReaderCommand, &'static str> {
    let mut bundle =
        PatchbayNavigationProjection::for_graph(face).map_err(|_| "no graph on this Face")?;
    if let Some(name) = subject {
        let subjects = face
            .subjects
            .iter()
            .filter(|item| matches!(item.role, FaceRole::Gear | FaceRole::Port | FaceRole::Cord));
        let identity = resolve_name(
            name,
            subjects
                .clone()
                .map(|item| (item.identity.as_str(), item.name.as_str())),
        )
        .or_else(|error| {
            if error == AMBIGUOUS_NAME {
                return Err(error);
            }
            resolve_name(
                name,
                subjects.filter_map(|item| {
                    let semantic = face.properties.iter().find_map(|property| {
                        if property.subject != item.identity || property.name != "semantic-id" {
                            return None;
                        }
                        match &property.value {
                            FacePropertyValue::Identity(identity) => Some(identity.as_str()),
                            _ => None,
                        }
                    })?;
                    let short_name = semantic.rsplit('/').next()?;
                    Some((item.identity.as_str(), short_name))
                }),
            )
        })?;
        bundle
            .disclose_subject(face, identity)
            .map_err(|_| "cannot inspect this graph subject")?;
    } else {
        bundle.cursor.focus = None;
        bundle.cursor.depth = FaceDepth::Exact;
    }
    let projection = bundle
        .graph_reading_projection(face)
        .map_err(|_| "cannot read this graph projection")?;
    Ok(ReaderCommand::ReadProjection(Box::new(ReaderProjection {
        speech,
        navigation: bundle.navigation,
        projection,
        cursor: bundle.cursor,
    })))
}

pub(super) fn focus_action(face: &Face, query: &str) -> Result<ReaderCommand, &'static str> {
    let actions = face.actions.iter();
    let exact = resolve_name(
        query,
        actions
            .clone()
            .map(|action| (action.identity.as_str(), action.name.as_str())),
    );
    let Some((name, target)) = query.rsplit_once(" for ") else {
        return exact.map(|identity| ReaderCommand::FocusAction(identity.into()));
    };
    exact
        .or_else(|_| {
            resolve_name(
                name,
                actions.filter_map(|action| {
                    face.subjects.iter().find(|subject| {
                        subject.identity == action.target
                            && subject.name.eq_ignore_ascii_case(target)
                    })?;
                    Some((action.identity.as_str(), action.name.as_str()))
                }),
            )
        })
        .map(|identity| ReaderCommand::FocusAction(identity.into()))
}

/// Prefer an exact identity and accept a name only when it is unambiguous.
const AMBIGUOUS_NAME: &str = "name is ambiguous, use the exact identity";

fn resolve_name<'a>(
    query: &str,
    candidates: impl Iterator<Item = (&'a str, &'a str)>,
) -> Result<&'a str, &'static str> {
    let mut matched = None;
    let mut ambiguous = false;
    for (identity, name) in candidates {
        if identity == query {
            return Ok(identity);
        }
        if name.eq_ignore_ascii_case(query) {
            ambiguous |= matched.replace(identity).is_some();
        }
    }
    if ambiguous {
        return Err(AMBIGUOUS_NAME);
    }
    matched.ok_or("no matching identity or name on this Face")
}
