//! Independent issuer evidence in the jointly administered profile. A
//! caller-supplied Body label or unsigned portable receipt alone cannot move
//! this Host. The target's live owner still decides admission and presence.
use super::*;
use conduit_body::{AdmissionManager, PortableInvitation, SpawnInvitationSecret};

fn manager(root: &Path) -> Result<AdmissionManager, String> {
    private(root)?;
    private(&root.join("body"))?;
    for file in [
        "body/owner-transaction.json",
        "body/admission-transaction.json",
        "body/owner-admissions.json",
    ] {
        if exists(&root.join(file))? {
            return Err("destination admission unsettled".into());
        }
    }
    let file = root.join("body/admission.json");
    super::super::stop::regular(&file)?;
    serde_json::from_slice(&bounded_read(&file, host::MAXIMUM_BODY_ADMISSION_BYTES)?)
        .map_err(|_| "invalid destination admission".into())
}
pub(super) fn eligible(root: &Path, body: &str, member: &HostId) -> Result<(), String> {
    let m = manager(root)?;
    if m.body_id.as_str() != body || m.receipts.iter().any(|r| &r.credential.host_id == member) {
        return Err("destination already knows this Host or differs".into());
    }
    Ok(())
}
fn selected(state: &Path) -> Result<Option<Transition>, String> {
    let installed = host::read_installation(&state.join("installation.json"))?;
    if installed.schema != RESERVED {
        return Ok(None);
    }
    let row = transition(&state.join(RECEIPT))?;
    let target = host::read_installation(&row.destination_root.join("installation.json"))?;
    if target.host_id != row.request.destination_owner.as_str()
        || target
            .body_state
            .is_none_or(|b| b.body_id != row.request.next.as_str())
    {
        return Err("destination owner changed".into());
    }
    Ok(Some(row))
}
pub(in crate::durable_host) fn check_invitation(
    state: &Path,
    inv: &PortableInvitation,
    key: [u8; 32],
) -> Result<(), String> {
    let Some(row) = selected(state)? else {
        return Ok(());
    };
    if row.request.next != inv.claim.body_id
        || !manager(&row.destination_root)?.recognizes_invitation(
            &inv.claim,
            key,
            host::current_time_millis()?,
        )
    {
        return Err("invitation not current at approved destination".into());
    }
    Ok(())
}
pub(in crate::durable_host) fn check_receipt(
    state: &Path,
    c: &MembershipCredential,
    pending: &host::invitation::PendingBodyJoin,
) -> Result<(), String> {
    let Some(row) = selected(state)? else {
        return Ok(());
    };
    let key = SpawnInvitationSecret::from_csprng_bytes(pending.invitation.secret)
        .map_err(|_| "invalid invitation key")?;
    let ad = &pending.request.host_advertisement;
    let status = super::super::Status {
        schema: "conduit.body/installed-status@1".into(),
        body_id: c.body_id.clone(),
        part_id: c.part_id.clone(),
        membership_credential_sha256: digest(
            &serde_json::to_vec_pretty(c).map_err(|e| e.to_string())?,
        ),
        host_id: ad.host_id.clone(),
        boot_id: Some(ad.boot_id.clone()),
        offer_generation: Some(ad.offer_generation),
        presence: "current".into(),
        membership: "admitted".into(),
        plan_created: false,
        play_created: false,
    };
    let current = crate::durable_host_control::review_member(&row.destination_root, status)?;
    if current.body_id != row.request.next
        || current.member_key_sha256 != digest(&key.verifying_key())
    {
        return Err("admitted membership differs from approved Join".into());
    }
    Ok(())
}
