//! Explicit standing metadata contact followed by the current finite member protocol.
//! One accepted client and one exact encounter; no descriptor cache or authority.
use super::*;
use crate::durable_host::membership::{prepare_member_contact, MemberContact};
use conduit_std_host::secure_websocket::SecureWebSocketLine;
use std::time::Instant;

const ACCEPT_MILLIS: u64 = 3_000;
const FIRST_FRAME_MILLIS: u64 = 3_000;
const MAX_CLIENT_MILLIS: u64 = 60_000;

/// Explicit network service selection. `ttl_seconds` bounds each resolved
/// encounter, not a retry, session renewal, or automatic membership transition.
#[allow(clippy::too_many_arguments)]
pub(crate) fn serve_standing_body_member_route(
    state: &Path,
    credential_path: &Path,
    ttl_seconds: u64,
    bind: SocketAddr,
    public_url: &str,
    certificate: &Path,
    private_key: &Path,
    authorize: bool,
) -> Result<(), String> {
    validate_lifetime(ttl_seconds)?;
    let (contact, selected, listener) = prepare_member_contact(
        state,
        credential_path,
        bind,
        public_url,
        certificate,
        private_key,
        authorize,
        MAXIMUM_ROUTE_FRAME_BYTES as u32,
    )?;
    // This descriptor selects the continuing contact, not a current encounter.
    let encoded = serde_json::to_vec(&contact).map_err(|_| "member contact encoding failed")?;
    if encoded.len() > 16 * 1024 {
        return Err("member contact exceeds its finite descriptor bound".into());
    }
    let mut output = std::io::stdout().lock();
    output
        .write_all(&encoded)
        .and_then(|_| output.write_all(b"\n"))
        .and_then(|_| output.flush())
        .map_err(|_| "member contact publication failed")?;
    drop(output);
    loop {
        let mut line = match listener.accept_with_timeout(Duration::from_millis(ACCEPT_MILLIS)) {
            Ok(line) => line,
            Err(SecureWebSocketError::AcceptDeadline) => continue,
            // A failed bounded TLS handshake belongs to this pending client;
            // it does not retire the explicitly selected standing listener.
            Err(SecureWebSocketError::Handshake | SecureWebSocketError::Tls) => continue,
            Err(error) => return Err(format!("standing member accept: {error:?}")),
        };
        let result = serve_client(
            state,
            &contact,
            &selected,
            ttl_seconds,
            &listener,
            &mut line,
        );
        if let Err(error) = result {
            let code = if error.len() <= 256 && error.bytes().all(|byte| (32..=126).contains(&byte))
            {
                error.as_str()
            } else {
                "member-contact-refusal-detail-invalid"
            };
            eprintln!("standing member contact refused: {code}");
            refuse(&mut line, &error);
        }
        let _ = line.close();
    }
}

fn validate_lifetime(ttl_seconds: u64) -> Result<(), String> {
    if !(1..=600).contains(&ttl_seconds) {
        return Err("standing member encounter requires a finite 1..600 second lifetime".into());
    }
    Ok(())
}

fn serve_client(
    state: &Path,
    contact: &MemberContact,
    selected: &MembershipCredential,
    ttl_seconds: u64,
    listener: &SecureWebSocketListener,
    line: &mut SecureWebSocketLine,
) -> Result<(), String> {
    // No peer bytes can renew this initial handshake/request cutoff.
    line.replace_input_deadline(Instant::now() + Duration::from_millis(FIRST_FRAME_MILLIS))
        .map_err(|error| format!("member contact input deadline: {error:?}"))?;
    if crate::durable_host_control::startup_member::owner_peer(state)? != contact.owner {
        return Err("standing member owner differs from the independently selected pin".into());
    }
    let (encounter, frame) = resolve_on_line(
        contact,
        selected,
        ttl_seconds,
        current_time_millis,
        line,
        |line, encounter| {
            let left = encounter
                .candidate
                .expires_at_millis
                .saturating_sub(current_time_millis()?);
            if left == 0 {
                return Err("resolved member encounter expired".into());
            }
            line.replace_input_deadline(
                Instant::now() + Duration::from_millis(left.min(MAX_CLIENT_MILLIS)),
            )
            .map_err(|error| format!("resolved member deadline: {error:?}"))?;
            line.set_read_timeout(Some(Duration::from_millis(left.min(10_000))))
                .map_err(|error| format!("resolved member input timeout: {error:?}"))?;
            Ok(())
        },
    )?;
    match frame {
        frame @ MemberReturnFrame::Resume { .. } => {
            current_member::serve(state, &encounter, listener, line, frame)
        }
        frame @ MemberReturnFrame::Advertise { .. } => {
            // PartReturn changes only membership. A later current-member
            // carrier independently authenticates before receiving a Face grant.
            drop(exchange(state, &encounter, line, frame)?);
            Ok(())
        }
        _ => Err("resolved contact requires the existing member authentication frame".into()),
    }
}

/// Exactly one metadata response and one following authentication frame on
/// the same borrowed connection. The hook installs its fixed submission cutoff.
fn resolve_on_line<L: BinaryRoute>(
    contact: &MemberContact,
    selected: &MembershipCredential,
    ttl_seconds: u64,
    now: impl FnOnce() -> Result<u64, String>,
    line: &mut L,
    next_deadline: impl FnOnce(&mut L, &MemberEncounter) -> Result<(), String>,
) -> Result<(MemberEncounter, MemberReturnFrame), String> {
    let request = receive(line)?;
    let encounter = resolve(contact, selected, ttl_seconds, now()?, request)?;
    send(
        line,
        &MemberReturnFrame::ContactResolved {
            schema: MEMBER_CONTACT_RESOLUTION_SCHEMA.into(),
            encounter: Box::new(encounter.clone()),
        },
    )?;
    next_deadline(line, &encounter)?;
    // Metadata is not a continuation ticket usable on another connection.
    let frame = receive(line)?;
    Ok((encounter, frame))
}

fn resolve(
    contact: &MemberContact,
    selected: &MembershipCredential,
    ttl_seconds: u64,
    now: u64,
    request: MemberReturnFrame,
) -> Result<MemberEncounter, String> {
    validate_lifetime(ttl_seconds)?;
    contact.validate(selected)?;
    let MemberReturnFrame::ResolveContact {
        schema,
        body_id,
        part_id,
        host_id,
    } = request
    else {
        return Err("standing member contact requires explicit resolution".into());
    };
    if schema != MEMBER_CONTACT_RESOLUTION_SCHEMA
        || body_id != selected.body_id
        || part_id != selected.part_id
        || host_id != selected.host_id
    {
        return Err("member contact resolution differs from selected retained scope".into());
    }
    Ok(MemberEncounter {
        schema: MEMBER_ROUTE_SCHEMA.into(),
        body_id,
        part_id,
        host_id,
        candidate: RendezvousCandidate {
            candidate_id: "candidate/standing-body-member-route".into(),
            line_family: RendezvousLineFamily::AuthenticatedTlsStream,
            reachability: contact.reachability.clone(),
            authentication: contact.authentication.clone(),
            expires_at_millis: now
                .checked_add(ttl_seconds * 1000)
                .ok_or("member contact expiry overflow")?,
            maximum_attempts: contact.maximum_attempts,
            attempt_timeout_millis: contact.attempt_timeout_millis,
        },
    })
}

#[cfg(test)]
#[path = "member_contact/tests.rs"]
mod tests;
