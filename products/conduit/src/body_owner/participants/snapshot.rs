//! Prepare owner Face and Show responses without blocking the carrier lease reader.
use super::{Out, PROTOCOL};
use conduit_face::{
    OwnerFaceSnapshotRequest, OwnerFaceSnapshotResponse, RemoteOwnerMaskRouteSeal,
    OWNER_FACE_RESPONSE_SCHEMA,
};
use std::path::Path;

pub(super) fn respond(
    directory: Option<&Path>,
    mut request: OwnerFaceSnapshotRequest,
    full_offered: bool,
    select_route: impl FnOnce() -> Result<RemoteOwnerMaskRouteSeal, String>,
) -> Out {
    let mut select_route = Some(select_route);
    let prefetched = if full_offered {
        match select_route.take().expect("route selection is available")() {
            Ok(route) => Some(route),
            Err(error) => {
                eprintln!("browser Face route selection failed: {error}");
                return refused("owner-mask-route-unavailable");
            }
        }
    } else {
        None
    };
    request.last_seen_revision = None;
    request.last_seen_identity = None;
    // The serialized owner checks the exact admitted credential and current Part.
    let result = directory
        .ok_or_else(|| "owner Face requires the installed service actor".to_string())
        .and_then(|dir| crate::durable_host_control::face_snapshot(dir, request));
    let mut response = match result {
        Ok(response) => response,
        Err(error) => {
            return refused(match error.as_str() {
                "face-frame-pressure" => "face-frame-pressure",
                "owner-face-credential-not-admitted" => "face-credential-not-admitted",
                "owner-face-current-part-unavailable" => "face-current-part-unavailable",
                _ => "face-unavailable",
            });
        }
    };
    if let OwnerFaceSnapshotResponse::Snapshot {
        face,
        interactions_admitted,
        route,
        ..
    } = &mut response
    {
        let selection = match prefetched {
            Some(route) => Ok(route),
            None => select_route.expect("route selection was not prefetched")(),
        };
        match selection {
            Ok(selected)
                if selected.face_id == face.identity && selected.face_revision == face.revision =>
            {
                *interactions_admitted |= crate::durable_host_control::has_remote_mask_action(face);
                *route = Some(Box::new(selected));
            }
            Ok(_) => {
                eprintln!("browser Face route and snapshot identities differ");
                return refused("owner-mask-route-unavailable");
            }
            Err(error) => {
                eprintln!("browser Face route selection failed: {error}");
                return refused("owner-mask-route-unavailable");
            }
        }
    }
    Out::FaceSnapshotResponse {
        protocol: PROTOCOL,
        response,
    }
}

pub(super) fn refused(code: &str) -> Out {
    Out::FaceSnapshotResponse {
        protocol: PROTOCOL,
        response: OwnerFaceSnapshotResponse::Refused {
            schema: OWNER_FACE_RESPONSE_SCHEMA.into(),
            code: code.into(),
        },
    }
}

pub(super) fn show_response(result: Result<(), String>) -> Out {
    Out::FaceShowResponse {
        protocol: PROTOCOL,
        accepted: result.is_ok(),
        code: result.err().map_or_else(String::new, |error| {
            if error.contains("Stale") || error.contains("stale") {
                "stale-face-or-show".into()
            } else {
                "mask-show-unavailable".into()
            }
        }),
    }
}
