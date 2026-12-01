//! Admit the exact prepared owner Face on the current browser carrier.
use super::*;

/// Shared production response admission, also exercised by the genuine ABI proof.
pub(super) fn send_response(socket: &mut transport::Socket, frame: &Out) -> Result<(), String> {
    let Out::FaceSnapshotResponse {
        protocol: PROTOCOL,
        response,
    } = frame
    else {
        return Err("unsupported Face response frame".into());
    };
    let fits = match response {
        OwnerFaceSnapshotResponse::Snapshot {
            face,
            route: Some(route),
            ..
        } if conduit_browser_mask_offer::full_profile::selected(&route.planned_mask) => {
            use conduit_browser_mask_offer::full_profile::bounded_json_bytes;
            use conduit_host_browser_make as bounds;
            bounded_json_bytes(face, bounds::OWNER_FACE_FULL_MAXIMUM_FACE_BYTES as usize).is_ok()
                && bounded_json_bytes(route, bounds::OWNER_FACE_FULL_MAXIMUM_ROUTE_BYTES as usize)
                    .is_ok()
                && bounded_json_bytes(
                    response,
                    bounds::OWNER_FACE_FULL_MAXIMUM_RESPONSE_BYTES as usize,
                )
                .is_ok()
        }
        _ => {
            serde_json::to_vec(response)
                .map_err(|e| format!("encode owner Mask route: {e}"))?
                .len()
                <= conduit_face::MAX_OWNER_FACE_RESPONSE_BYTES
        }
    };
    if fits {
        socket.send(frame)
    } else {
        socket.send(&Out::FaceSnapshotResponse {
            protocol: PROTOCOL,
            response: OwnerFaceSnapshotResponse::Refused {
                schema: OWNER_FACE_RESPONSE_SCHEMA.into(),
                code: "face-route-frame-pressure".into(),
            },
        })
    }
}
