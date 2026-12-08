//! Commands that select an exact Patchbay projection for text or speech.
use conduit_face::{Face, FaceDepth, FaceRole};
use conduit_std_host::spoken_face_mask::{ReaderCommand, ReaderProjection};
use patchbay_application::PatchbayNavigationProjection;

pub(super) fn parse(line: &str, face: &Face) -> Option<Result<ReaderCommand, &'static str>> {
    let subject = if line == "read graph" {
        None
    } else {
        Some(line.strip_prefix("inspect graph ")?)
    };
    Some(read_graph(face, subject))
}

fn read_graph(face: &Face, subject: Option<&str>) -> Result<ReaderCommand, &'static str> {
    let mut bundle =
        PatchbayNavigationProjection::for_graph(face).map_err(|_| "no graph on this Face")?;
    if let Some(name) = subject {
        let identity = resolve_name(
            name,
            face.subjects
                .iter()
                .filter(|item| {
                    matches!(item.role, FaceRole::Gear | FaceRole::Port | FaceRole::Cord)
                })
                .map(|item| (item.identity.as_str(), item.name.as_str())),
        )?;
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
        navigation: bundle.navigation,
        projection,
        cursor: bundle.cursor,
    })))
}

/// Prefer an exact identity and accept a name only when it is unambiguous.
pub(super) fn resolve_name<'a>(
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
        return Err("name is ambiguous, use the exact identity");
    }
    matched.ok_or("no matching identity or name on this Face")
}
