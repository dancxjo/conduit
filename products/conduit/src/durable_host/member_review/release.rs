//! Linux co-administration only. Private original owner control and exclusive
//! local installation custody are both required. No document grants authority.
use super::{
    super::{bounded_read, digest, membership, owner_lock, write_json_atomic, Installation},
    Projection,
};
use crate::durable_host as host;
use conduit_body::{BodyId, MembershipCredential, MembershipState, PartMembership};
use conduit_core::HostId;
use serde::{Deserialize, Serialize};
use std::{fs, os::unix::fs::MetadataExt, path::Path};

// Older selectors would treat the interval before Join as an ordinary
// fresh Host. Only a reader that understands the destination may run it.
pub(in crate::durable_host) const RESERVED: &str = "conduit.install/reserved-join@1";
pub(in crate::durable_host) mod destination;
mod publication;
const STOP: &str = "member-stopped.json";
const PENDING: &str = "member-release-pending.json";
const RECEIPT: &str = "member-release.json";
const ARCHIVE: &str = "retired-member";
const LIMIT: u64 = 64 * 1024;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Withdrawal {
    pub(crate) credential: MembershipCredential,
    owner: HostId,
    review: Projection,
    next: BodyId,
    destination_owner: HostId,
    pub(crate) commit: bool,
    resume: bool,
}
impl Withdrawal {
    pub(crate) fn digest(&self) -> Result<String, String> {
        serde_json::to_vec(self)
            .map(|b| digest(&b))
            .map_err(|e| e.to_string())
    }
    pub(crate) fn check(
        &self,
        owner: &HostId,
        body: &BodyId,
        key: [u8; 32],
        part: &PartMembership,
        revision: u64,
    ) -> Result<(), String> {
        let c = &self.credential;
        let r = &self.review;
        let retained =
            Projection::from_admission(c, r.admitted_offer_generation, r.membership_revision, key)?;
        if &self.owner != owner
            || owner == &c.host_id
            || body != &c.body_id
            || &self.next == body
            || self.next.as_str().is_empty()
            || self.next.as_str().len() > 256
            || r != &retained
            || r.admitted_offer_generation.0 == 0
            || r.membership_revision == 0
            || part.part_id != c.part_id
            || revision < r.membership_revision
        {
            return Err("member-revoke-foreign-scope".into());
        }
        match (&part.current, part.state == MembershipState::Revoked) {
            (Some(o), false)
                if o.host_id == c.host_id
                    && o.boot_id == c.boot_id
                    && o.offer_generation == r.admitted_offer_generation
                    && revision == r.membership_revision =>
            {
                Ok(())
            }
            // Reopening an owner detaches prior Boots. Only an explicit recovery
            // of a locally persisted intent may settle that exact latest receipt.
            (None, _) if self.resume && revision > r.membership_revision => Ok(()),
            _ => Err("member-revoke-stale-review".into()),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stopped {
    selector: String,
    unit: String,
    review: Projection,
}
pub(super) fn record_stop(
    root: &Path,
    selector: &[u8],
    unit: &[u8],
    review: Projection,
) -> Result<(), String> {
    write_json_atomic(
        &root.join(STOP),
        &Stopped {
            selector: digest(selector),
            unit: digest(unit),
            review,
        },
    )
}
pub(in crate::durable_host) fn invalidate_stop(root: &Path) -> Result<(), String> {
    if exists(&root.join(STOP))? {
        super::stop::regular(&root.join(STOP))?;
        fs::remove_file(root.join(STOP)).map_err(|e| e.to_string())?;
        sync(root)?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transition {
    schema: String,
    request: Withdrawal,
    destination_root: std::path::PathBuf,
    before: String,
    after: String,
    revoked_at: Option<u64>,
}
fn exists(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}
fn sync(root: &Path) -> Result<(), String> {
    fs::File::open(root)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
fn read(path: &Path) -> Result<Vec<u8>, String> {
    super::stop::regular(path)?;
    bounded_read(path, LIMIT)
}
fn private(root: &Path) -> Result<(), String> {
    let m = root.symlink_metadata().map_err(|e| e.to_string())?;
    if !root.is_absolute()
        || root.canonicalize().map_err(|e| e.to_string())? != root
        || !m.is_dir()
        || m.mode() & 0o077 != 0
        || m.uid() != unsafe { libc::geteuid() }
    {
        return Err("private local installation required".into());
    }
    Ok(())
}
fn transition(path: &Path) -> Result<Transition, String> {
    let row: Transition =
        serde_json::from_slice(&read(path)?).map_err(|_| "invalid member release record")?;
    if !row.destination_root.is_absolute()
        || row.schema != "conduit.install/member-release@1"
        || !host::valid_digest(&row.before)
        || !host::valid_digest(&row.after)
        || row.request.next == row.request.credential.body_id
        || row.request.commit
        || row.request.resume
    {
        return Err("invalid member release".into());
    }
    Ok(row)
}
pub(in crate::durable_host) fn no_pending(root: &Path) -> Result<(), String> {
    if exists(&root.join(PENDING))? {
        return Err("member release pending; keep stopped and resume the exact release".into());
    }
    Ok(())
}
pub(in crate::durable_host) fn destination(
    root: &Path,
    installed: &Installation,
) -> Result<Option<BodyId>, String> {
    no_pending(root)?;
    let path = root.join(RECEIPT);
    if !exists(&path)? {
        if installed.schema == RESERVED || exists(&root.join(ARCHIVE))? {
            return Err("missing member release receipt".into());
        }
        return Ok(None);
    }
    let row = transition(&path)?;
    private(&root.join(ARCHIVE))?;
    if row
        .revoked_at
        .is_none_or(|r| r <= row.request.review.membership_revision)
        || row.request.credential.host_id.as_str() != installed.host_id
        || installed.body_state.is_some()
        || (installed.joined_body_state.is_none() != (installed.schema == RESERVED))
        || (installed.schema == RESERVED
            && digest(&serde_json::to_vec_pretty(installed).map_err(|e| e.to_string())?)
                != row.after)
        || installed
            .joined_body_state
            .as_ref()
            .is_some_and(|b| b.body_id != row.request.next.as_str())
    {
        return Err("member release selector mismatch".into());
    }
    Ok(Some(row.request.next))
}

pub(in crate::durable_host) fn run(
    state: &Path,
    owner: &Path,
    review_file: &Path,
    next: &str,
    next_owner: &Path,
    resume: bool,
) -> Result<(), String> {
    private(state)?;
    private(owner)?;
    if state == owner
        || next.is_empty()
        || next.len() > 256
        || next.chars().any(char::is_whitespace)
    {
        return Err("distinct original owner and exact next Body required".into());
    }
    private(next_owner)?;
    if next_owner == state || next_owner == owner {
        return Err("destination must be an independent owner".into());
    }
    for path in [state.join("control.token"), owner.join("control.token")] {
        let m = super::stop::regular(&path)?;
        if m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } || m.len() != 32 {
            return Err("local control custody required".into());
        }
    }
    let held_host = owner_lock::acquire(state)?;
    let held_body = owner_lock::body(state)?;
    let held_claim = owner_lock::claim(state)?;
    let _original = owner_lock::claim(owner)?;
    let _destination = owner_lock::claim(next_owner)?;
    host::arm_release::require_no_pending(state)?;
    let pending = state.join(PENDING);
    let retired = state.join(ARCHIVE);
    let active = state.join("body");
    if exists(&pending)? != resume
        || exists(&state.join(RECEIPT))?
        || exists(&retired)? == exists(&active)?
        || (!resume && (exists(&retired)? || exists(&state.join(publication::STAGE))?))
    {
        return Err("member release requires exact initial state or --resume".into());
    }
    let directory = if exists(&retired)? { &retired } else { &active };
    private(directory)?;
    for name in [
        "runtime.json",
        "runtime.tmp",
        "installation.tmp",
        "remote-cancellation.signal",
        "remote-cancellation.signal.pending",
    ] {
        if exists(&state.join(name))? {
            return Err("member release requires clean stopped state".into());
        }
    }
    for name in [
        "pending-join.json",
        "owner-transaction.json",
        "admission-transaction.json",
        "recording-generation.json",
    ] {
        if exists(&directory.join(name))? {
            return Err("member release refuses pending work".into());
        }
    }
    let supplied: Projection = serde_json::from_slice(&bounded_read(review_file, 16 * 1024)?)
        .map_err(|_| "invalid owner review")?;
    let stopped: Stopped = serde_json::from_slice(&read(&state.join(STOP))?)
        .map_err(|_| "missing clean stop evidence")?;
    if supplied != stopped.review
        || stopped.unit != digest(&read(&state.join("conduit-host.service"))?)
        || supplied.body_id.as_str() == next
    {
        return Err("member release stop differs from review or destination".into());
    }
    let original = host::read_installation(&owner.join("installation.json"))?;
    if original
        .body_state
        .as_ref()
        .is_none_or(|b| b.body_id != supplied.body_id.as_str())
    {
        return Err("member release requires original owner".into());
    }
    let other = host::read_installation(&next_owner.join("installation.json"))?;
    let biography = host::installation_read::checked_biography(
        other
            .body_state
            .as_ref()
            .ok_or("missing destination owner")?,
    )?;
    if biography.body_id.as_str() != next
        || other.host_id == original.host_id
        || other.host_id == supplied.host_id.as_str()
        || (!resume
            && (biography.body.state != conduit_body::BodyState::Lulled
                || biography.membership.parts.iter().any(|p| {
                    p.current
                        .as_ref()
                        .is_some_and(|o| o.host_id == supplied.host_id)
                })))
    {
        return Err("ineligible destination".into());
    }
    if !resume {
        destination::eligible(next_owner, next, &supplied.host_id)?;
    }
    let selector = state.join("installation.json");
    let bytes = read(&selector)?;
    let mut installed: Installation =
        serde_json::from_slice(&bytes).map_err(|_| "invalid member selector")?;
    let mut row = if resume {
        transition(&pending)?
    } else {
        let credential = membership::load_joined_credential(state, &installed)?;
        membership::check_member_key(state, &credential, &supplied.member_key_sha256)?;
        installed.joined_body_state = None;
        installed.schema = RESERVED.into();
        Transition {
            schema: "conduit.install/member-release@1".into(),
            destination_root: next_owner.to_path_buf(),
            request: Withdrawal {
                credential,
                destination_owner: other.host_id.as_str().into(),
                owner: original.host_id.as_str().into(),
                review: supplied.clone(),
                next: biography.body_id.clone(),
                commit: false,
                resume: false,
            },
            before: digest(&bytes),
            after: digest(&serde_json::to_vec_pretty(&installed).map_err(|e| e.to_string())?),
            revoked_at: None,
        }
    };
    let old = digest(&bytes) == row.before;
    if row.before != stopped.selector
        || row.request.review != supplied
        || row.request.owner.as_str() != original.host_id
        || row.request.next.as_str() != next
        || row.destination_root != next_owner
        || row.request.destination_owner.as_str() != other.host_id
        || installed.host_id != supplied.host_id.as_str()
        || installed.body_state.is_some()
        || (!old
            && (digest(&bytes) != row.after || directory != &retired || row.revoked_at.is_none()))
        || (directory == &retired && row.revoked_at.is_none())
    {
        return Err("member release differs from exact retained intent".into());
    }
    installed.joined_body_state = None;
    installed.schema = RESERVED.into();
    let after = serde_json::to_vec_pretty(&installed).map_err(|e| e.to_string())?;
    if digest(&after) != row.after {
        return Err("member release selector changed".into());
    }
    if directory == &active {
        let current: Installation =
            serde_json::from_slice(&bytes).map_err(|_| "member selector malformed")?;
        let actual = membership::load_joined_credential(state, &current)?;
        if actual != row.request.credential {
            return Err("member credential changed during withdrawal".into());
        }
        membership::check_member_key(state, &actual, &supplied.member_key_sha256)?;
    }
    let mut request = row.request.clone();
    request.resume = resume;
    use crate::durable_host_control::member_stop::withdraw;
    let (revoked, _) = withdraw(owner, request.clone())?;
    if !resume {
        let encoded = serde_json::to_vec_pretty(&row).map_err(|e| e.to_string())?;
        if encoded.len() as u64 + 20 > LIMIT {
            return Err("release intent exceeds storage bound".into());
        }
        host::write_bytes_atomic(&pending, &encoded)?;
    }
    if !revoked {
        if row.revoked_at.is_some() {
            return Err("original owner lost prior revocation".into());
        }
        request.commit = true;
    }
    let (confirmed, revision) = withdraw(owner, request)?;
    if !confirmed
        || revision <= supplied.membership_revision
        || row.revoked_at.is_some_and(|r| r > revision)
    {
        return Err("original owner withdrawal unconfirmed".into());
    }
    let committed = host::read_installation(&owner.join("installation.json"))?;
    let evidence = host::installation_read::checked_biography(
        committed
            .body_state
            .as_ref()
            .ok_or("missing owner after release")?,
    )?;
    if committed.host_id != original.host_id
        || evidence.body_id != supplied.body_id
        || evidence.membership.revision.0 != revision
        || !evidence.membership.parts.iter().any(|p| {
            p.part_id == supplied.part_id
                && p.state == MembershipState::Revoked
                && p.current.is_none()
        })
    {
        return Err("retained owner revocation differs; keep stopped".into());
    }
    row.revoked_at = Some(revision);
    write_json_atomic(&pending, &row)?;
    if !held_host.still_names(&state.join("host-owner.lock"))
        || !held_body.still_names(&state.join("body-owner.lock"))
        || !held_claim.still_names(&state.join("membership-claim.lock"))
        || read(&selector)? != bytes
        || exists(&state.join("runtime.json"))?
    {
        return Err("member custody changed; keep stopped".into());
    }
    if directory == &active {
        fs::rename(&active, &retired).map_err(|e| e.to_string())?;
        sync(state)?;
    }
    if old {
        publication::select(state, &after)?;
    }
    fs::rename(&pending, state.join(RECEIPT)).map_err(|e| e.to_string())?;
    sync(state)?;
    println!("Original Part permanently revoked. Host stopped and reserved for explicit Join to {next}. No admission or data transfer performed.");
    Ok(())
}
