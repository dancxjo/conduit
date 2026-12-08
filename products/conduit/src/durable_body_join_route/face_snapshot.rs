//! One owner Face on the admitted native carrier, with an optional sealed return.

use super::*;
use crate::durable_host::owner::MemberPresentationBasis;

pub(super) fn serve_optional_face_snapshot(
    line: &mut conduit_std_host::secure_websocket::SecureWebSocketLine,
    listener: &SecureWebSocketListener,
    state_dir: &Path,
    member: &MemberPresentationBasis,
    encounter_expiry: Option<u64>,
    authenticated_session: Option<&conduit_core::LinkBindingId>,
) -> Result<Option<return_route::Grant>, String> {
    use std::io::ErrorKind;
    let left = encounter_expiry.map_or(Ok(15_000), |expiry| {
        Ok::<_, String>(expiry.saturating_sub(current_time_millis()?).min(15_000))
    })?;
    if left == 0 {
        return Err("member presentation encounter expired".into());
    }
    line.set_read_timeout(Some(Duration::from_millis(left)))
        .map_err(|error| format!("set owner Face deadline: {error:?}"))?;
    let mut bytes = vec![0; MAX_OWNER_FACE_RESPONSE_BYTES];
    let length = match line.receive_binary(&mut bytes) {
        Ok(length) => length,
        Err(SecureWebSocketError::Disconnected)
        | Err(SecureWebSocketError::Transport(
            ErrorKind::TimedOut
            | ErrorKind::WouldBlock
            | ErrorKind::UnexpectedEof
            | ErrorKind::ConnectionReset,
        )) => {
            return Ok(None);
        }
        Err(error) => return Err(format!("receive owner Face request: {error:?}")),
    };
    #[cfg(not(target_os = "linux"))]
    let _ = authenticated_session;
    #[cfg(target_os = "linux")]
    if let (Some(session), Some(expiry)) = (authenticated_session, encounter_expiry) {
        if super::recording::serve_if_requested(line, state_dir, session, expiry, &bytes[..length])?
        {
            return Ok(None);
        }
    }
    let (request, return_requested, mask) = return_route::decode_face_request(&bytes[..length])?;
    let credential = &member.credential;
    if !request.has_exact_basis()
        || request.credential_id != credential.credential_id.as_str()
        || request.body_id != credential.body_id
        || request.part_id != credential.part_id
        || request.host_id != credential.host_id
        || request.boot_id != credential.boot_id
    {
        send(
            line,
            &OwnerFaceSnapshotResponse::Refused {
                schema: OWNER_FACE_RESPONSE_SCHEMA.into(),
                code: "face-credential-mismatch".into(),
            },
        )?;
        return Err("owner Face request differs from the admitted guest".into());
    }
    let mut response = crate::durable_host_control::face_snapshot(state_dir, request)
        .unwrap_or_else(|error| OwnerFaceSnapshotResponse::Refused {
            schema: OWNER_FACE_RESPONSE_SCHEMA.into(),
            code: if error == "face-frame-pressure" {
                "face-frame-pressure"
            } else {
                "face-unavailable"
            }
            .into(),
        });
    let mut grant = match &response {
        OwnerFaceSnapshotResponse::Snapshot { face, .. } if return_requested => {
            let mut grant = return_route::Grant::issue_until(member, mask, encounter_expiry)?;
            grant.select_face_interactions(face);
            Some(grant)
        }
        _ => None,
    };
    let selected = if let (Some(grant), OwnerFaceSnapshotResponse::Snapshot { route, .. }) =
        (grant.as_ref(), &mut response)
    {
        let result = crate::durable_host_control::local_face_snapshot(state_dir).and_then(
            |(_, owner_offer)| grant.seal_mask_route(listener, state_dir, &owner_offer, 0),
        );
        match result {
            Ok(selected) => {
                *route = Some(Box::new(selected));
                true
            }
            Err(error) => {
                eprintln!("native owner Mask route refused: {error}");
                false
            }
        }
    } else {
        false
    };
    if let OwnerFaceSnapshotResponse::Snapshot {
        interactions_admitted,
        ..
    } = &mut response
    {
        *interactions_admitted = selected
            && grant
                .as_ref()
                .is_some_and(return_route::Grant::interactions_admitted);
    }
    if !selected {
        grant = None;
    }
    response_document::send_for_profile(
        line,
        &response,
        conduit_conduitos_mask_offer::NativeMaskStorageProfile::owner_document_profile(
            &member.host_advertisement,
        ),
    )?;
    if let Some(grant) = &grant {
        send(line, grant)?;
    }
    Ok(grant)
}
