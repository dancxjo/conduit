//! Pinned contact resolution and current-member return entrance.
use super::*;
pub(super) fn connect(
    candidate: &RendezvousCandidate,
    timeout: Duration,
) -> Result<SecureWebSocketClientLine, String> {
    connect_selected(&candidate.reachability, &candidate.authentication, timeout)
}
fn connect_selected(
    reachability: &str,
    authentication: &conduit_body::RendezvousAuthentication,
    timeout: Duration,
) -> Result<SecureWebSocketClientLine, String> {
    let line = SecureWebSocketClientLine::connect_native_pinned(
        routed_join::route_address(reachability)?,
        reachability,
        &authentication.server_identity,
        authentication.transport_binding_sha256,
        timeout,
        crate::durable_host::presentation::native_carrier_policy::operation_budget(timeout)?,
    )
    .map_err(|error| format!("native pinned TLS:{error:?}"))?;
    line.set_read_timeout(Some(timeout))
        .map_err(|error| format!("native TLS deadline:{error:?}"))?;
    Ok(line)
}
pub(super) fn resolve(
    contact: &membership::MemberContact,
    credential: &MembershipCredential,
    raw: &mut RawDocument,
) -> Result<(SecureWebSocketClientLine, routed_join::MemberEncounter), String> {
    use routed_join::{MemberReturnFrame as Frame, MEMBER_CONTACT_RESOLUTION_SCHEMA as SCHEMA};
    contact.validate(credential)?;
    let mut line = connect_selected(
        &contact.reachability,
        &contact.authentication,
        Duration::from_millis(u64::from(contact.attempt_timeout_millis)),
    )?;
    wire::send(
        &mut line,
        &Frame::ResolveContact {
            schema: SCHEMA.into(),
            body_id: credential.body_id.clone(),
            part_id: credential.part_id.clone(),
            host_id: credential.host_id.clone(),
        },
    )?;
    let Frame::ContactResolved { schema, encounter } =
        raw.member_control(&mut line, &["ContactResolved"])?
    else {
        return Err("native contact resolution response absent".into());
    };
    let now = durable_host::current_time_millis()?;
    if schema != SCHEMA
        || encounter.schema != routed_join::MEMBER_ROUTE_SCHEMA
        || encounter.body_id != credential.body_id
        || encounter.part_id != credential.part_id
        || encounter.host_id != credential.host_id
        || encounter.candidate.reachability != contact.reachability
        || encounter.candidate.authentication != contact.authentication
        || encounter.candidate.line_family != RendezvousLineFamily::AuthenticatedTlsStream
        || !(1..=600_000).contains(&encounter.candidate.expires_at_millis.saturating_sub(now))
        || !(1..=contact.attempt_timeout_millis)
            .contains(&encounter.candidate.attempt_timeout_millis)
        || !(1..=contact.maximum_attempts).contains(&encounter.candidate.maximum_attempts)
    {
        return Err("native resolved contact differs from independently pinned selection".into());
    }
    Ok((line, *encounter))
}
pub(super) fn return_on_line(
    state: &Path,
    prior: &MembershipCredential,
    actual: &HostAdvertisement,
    line: &mut SecureWebSocketClientLine,
    raw: &mut RawDocument,
) -> Result<MembershipCredential, String> {
    use routed_join::{MemberReturnFrame as Frame, MEMBER_RETURN_SCHEMA as SCHEMA};
    #[derive(Serialize)]
    struct Advertise<'a> {
        kind: &'static str,
        schema: &'static str,
        credential: &'a MembershipCredential,
        advertisement: &'a HostAdvertisement,
    }
    wire::send(
        line,
        &Advertise {
            kind: "Advertise",
            schema: SCHEMA,
            credential: prior,
            advertisement: actual,
        },
    )?;
    let Frame::Challenge { schema, challenge } = raw.member_control(line, &["Challenge"])? else {
        return Err("native member return challenge absent".into());
    };
    if schema != SCHEMA {
        return Err("native member return challenge schema".into());
    }
    let proof = membership::sign_return_challenge(
        state,
        prior,
        actual,
        &challenge,
        durable_host::current_time_millis()?,
    )?;
    wire::send(
        line,
        &Frame::Proof {
            schema: SCHEMA.into(),
            proof: durable_host::owner::MemberReturnProofDocument::encode(proof),
        },
    )?;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Admitted<'a> {
        kind: &'a str,
        schema: &'a str,
        #[serde(borrow)]
        credential: &'a RawValue,
        #[serde(borrow)]
        advertisement: &'a RawValue,
    }
    let bytes = raw.control_bytes(line)?;
    let reply: Admitted<'_> = serde_json::from_slice(bytes).map_err(|_| {
        super::member_codec::member_refusal(bytes).unwrap_or("native member return receipt")
    })?;
    if reply.kind != "Admitted"
        || reply.schema != SCHEMA
        || !wire::equals_serialized(reply.advertisement.get().as_bytes(), actual)?
    {
        return Err("native member return advertisement differs".into());
    }
    let credential: MembershipCredential =
        serde_json::from_str(reply.credential.get()).map_err(|_| "native returned credential")?;
    if credential.issued_at_millis < challenge.issued_at_millis
        || credential.issued_at_millis >= challenge.expires_at_millis
    {
        return Err("native returned credential time differs".into());
    }
    Ok(credential)
}
