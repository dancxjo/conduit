//! Independently selected contact scope and explicit pinned-listener preparation.
//! Contact metadata never authenticates membership or grants execution authority.
use super::*;
use conduit_body::{FederationPeer, RendezvousAuthentication};
use std::net::SocketAddr;
const SCHEMA: &str = "conduit.body/member-contact@1";
pub(in crate::durable_host) const MAXIMUM_CONTACT_BYTES: u64 = 16 * 1024;
const CONTACT_PATH: &str = "body/member-contact.json";
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::durable_host) struct MemberContact {
    pub schema: String,
    pub body_id: conduit_body::BodyId,
    pub part_id: conduit_body::PartId,
    pub host_id: conduit_core::HostId,
    pub owner: FederationPeer,
    pub reachability: String,
    pub authentication: RendezvousAuthentication,
    pub reconnect_after_millis: u64,
    pub attempt_timeout_millis: u32,
    pub maximum_attempts: u8,
}

impl MemberContact {
    pub(in crate::durable_host) fn address(&self) -> Result<SocketAddr, String> {
        let address: SocketAddr = self
            .reachability
            .strip_prefix("wss://")
            .and_then(|authority| authority.parse().ok())
            .ok_or("standing member contact requires a numeric wss socket address")?;
        if address.ip().is_unspecified() || address.ip().is_loopback() || address.port() == 0 {
            return Err("standing member contact requires a non-loopback numeric endpoint and positive port".into());
        }
        Ok(address)
    }

    pub(in crate::durable_host) fn validate(
        &self,
        credential: &MembershipCredential,
    ) -> Result<(), String> {
        self.address()?;
        if self.reachability.len() > 256
            || self.schema != SCHEMA
            || self.body_id != credential.body_id
            || self.part_id != credential.part_id
            || self.host_id != credential.host_id
            || self.owner.host_id == self.host_id
            || self.owner.host_id.as_str().is_empty()
            || self.owner.host_id.as_str().len() > 256
            || self.owner.boot_id.as_str().is_empty()
            || self.owner.boot_id.as_str().len() > 256
            || self.owner.offer_generation.0 == 0
            || self.owner.verifying_key == [0; 32]
            || self.authentication.transport_binding_sha256 == [0; 32]
            || self.authentication.server_identity != server_identity(&self.reachability)?
            || !(1_000..=60_000).contains(&self.reconnect_after_millis)
            || !(1..=3_000).contains(&self.attempt_timeout_millis)
            || !(1..=2).contains(&self.maximum_attempts)
        {
            return Err(
                "member contact differs from retained scope or bounded pinned policy".into(),
            );
        }
        Ok(())
    }
}

pub(in crate::durable_host) fn selected_owner(state: &Path) -> Result<FederationPeer, String> {
    Ok(selected_contact(state)?.owner)
}

pub(in crate::durable_host) fn selected_contact(state: &Path) -> Result<MemberContact, String> {
    let (_, contact) = selected_custody(state)?;
    Ok(contact)
}

pub(in crate::durable_host) fn selected_custody(
    state: &Path,
) -> Result<(MembershipCredential, MemberContact), String> {
    let installation = read_installation(&state.join("installation.json"))?;
    selected_custody_for_installation(state, &installation)
}

pub(in crate::durable_host) fn selected_custody_for_installation(
    state: &Path,
    installation: &super::super::Installation,
) -> Result<(MembershipCredential, MemberContact), String> {
    let path = state.join(CONTACT_PATH);
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() => (),
        Ok(_) => return Err("member contact must be a private regular file".into()),
        Err(_) => return Err("independently retained member owner pin is unavailable".into()),
    }
    let contact: MemberContact =
        serde_json::from_slice(&bounded_read(&path, MAXIMUM_CONTACT_BYTES)?)
            .map_err(|_| "invalid retained member contact")?;
    let credential = super::load_joined_credential(state, installation)?;
    contact.validate(&credential)?;
    Ok((credential, contact))
}
pub(in crate::durable_host) fn install_member_contact(
    state: &Path,
    descriptor: &Path,
    authorize: bool,
) -> Result<(), String> {
    if !authorize {
        return Err("selecting a member contact requires --authorize-route".into());
    }
    let _host = super::super::owner_lock::acquire(state)?;
    let installation = read_installation(&state.join("installation.json"))?;
    let credential = super::load_joined_credential(state, &installation)?;
    let contact: MemberContact =
        serde_json::from_slice(&bounded_read(descriptor, MAXIMUM_CONTACT_BYTES)?)
            .map_err(|_| "invalid member contact")?;
    contact.validate(&credential)?;
    super::super::write_json_atomic(&state.join(CONTACT_PATH), &contact)
}

fn server_identity(url: &str) -> Result<String, String> {
    let authority = url
        .strip_prefix("wss://")
        .and_then(|remainder| remainder.split('/').next())
        .ok_or("Body admission route is not wss")?;
    let identity = if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed
            .split(']')
            .next()
            .filter(|value| !value.is_empty())
    } else {
        authority
            .split(':')
            .next()
            .filter(|value| !value.is_empty())
    }
    .ok_or("Body admission route omitted its server identity")?;
    Ok(identity.into())
}

/// Bind only after the selected retained member and explicit network inputs
/// have been checked. The returned contact is public metadata, not admission.
#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
pub(in crate::durable_host) fn prepare_member_contact(
    state: &Path,
    credential_path: &Path,
    bind: SocketAddr,
    public_url: &str,
    certificate: &Path,
    private_key: &Path,
    authorize: bool,
    maximum_frame_bytes: u32,
) -> Result<
    (
        MemberContact,
        MembershipCredential,
        conduit_std_host::secure_websocket::SecureWebSocketListener,
    ),
    String,
> {
    if maximum_frame_bytes == 0 || u64::from(maximum_frame_bytes) > MAXIMUM_BODY_ADMISSION_BYTES {
        return Err("member contact frame bound is invalid".into());
    }
    if !authorize {
        return Err("exporting a member contact requires --authorize-route".into());
    }
    let selected: MembershipCredential =
        serde_json::from_slice(&bounded_read(credential_path, 64 * 1024)?)
            .map_err(|_| "invalid selected member credential")?;
    let truth = crate::durable_host_control::inspect_owned_body(state)?;
    let evidence: conduit_body::BodyBiographyEvidence = serde_json::from_value(
        truth
            .get("biography")
            .cloned()
            .ok_or("member contact owner biography absent")?,
    )
    .map_err(|_| "member contact owner biography invalid")?;
    if evidence.body_id != selected.body_id
        || !evidence.membership.parts.iter().any(|part| {
            part.part_id == selected.part_id
                && part.state == conduit_body::MembershipState::Admitted
                && part
                    .current
                    .as_ref()
                    .is_none_or(|current| current.host_id == selected.host_id)
        })
    {
        return Err("selected Part is not admitted in this original owner's Body".into());
    }
    drop(evidence);
    drop(truth);
    let listener = conduit_std_host::secure_websocket::SecureWebSocketListener::bind(
        bind,
        certificate,
        private_key,
        maximum_frame_bytes,
        true,
    )
    .map_err(|_| "member contact export TLS bind failed")?;
    if listener
        .local_addr()
        .map_err(|_| "member contact listener address unavailable")?
        != bind
    {
        return Err("member contact listener differs from authorized bind".into());
    }
    let contact = MemberContact {
        schema: SCHEMA.into(),
        body_id: selected.body_id.clone(),
        part_id: selected.part_id.clone(),
        host_id: selected.host_id.clone(),
        owner: crate::durable_host_control::startup_member::owner_peer(state)?,
        reachability: public_url.into(),
        authentication: RendezvousAuthentication {
            server_identity: server_identity(public_url)?,
            transport_binding_sha256: listener.certificate_binding_sha256(),
        },
        reconnect_after_millis: 1000,
        attempt_timeout_millis: 3000,
        maximum_attempts: 2,
    };
    contact.validate(&selected)?;
    Ok((contact, selected, listener))
}

/// Explicit finite export: the listener proves its selected address/certificate,
/// then closes. The public descriptor does not promise a continuing service.
#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
pub(in crate::durable_host) fn export_member_contact(
    state: &Path,
    credential_path: &Path,
    bind: SocketAddr,
    public_url: &str,
    certificate: &Path,
    private_key: &Path,
    authorize: bool,
) -> Result<(), String> {
    use std::io::Write;
    let (contact, _, listener) = prepare_member_contact(
        state,
        credential_path,
        bind,
        public_url,
        certificate,
        private_key,
        authorize,
        MAXIMUM_CONTACT_BYTES as u32,
    )?;
    let bytes = serde_json::to_vec(&contact).map_err(|_| "member contact encoding failed")?;
    if bytes.len() as u64 > MAXIMUM_CONTACT_BYTES {
        return Err("member contact exceeds its finite bound".into());
    }
    let mut output = std::io::stdout().lock();
    output
        .write_all(&bytes)
        .and_then(|_| output.write_all(b"\n"))
        .and_then(|_| output.flush())
        .map_err(|_| "member contact export failed")?;
    drop(listener);
    eprintln!("Public contact exported; no continuing contact listener is running.");
    Ok(())
}
#[cfg(not(unix))]
pub(in crate::durable_host) fn export_member_contact(
    _: &Path,
    _: &Path,
    _: SocketAddr,
    _: &str,
    _: &Path,
    _: &Path,
    _: bool,
) -> Result<(), String> {
    Err("member contact export requires local Unix owner control".into())
}
