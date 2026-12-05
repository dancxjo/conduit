//! One durable Owner challenge issued before a producer can sign or send.
use conduit_body::{CurrentMemberPayloadChallenge, FederationPeer, ResidentPlot};
use std::{fs, io::ErrorKind, path::Path};

const PATH: &str = "body/recording-challenge.json";
const SCHEMA: &str = "conduit.body/retained-recording-challenge@1";
const MAX_BYTES: u64 = 8 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Issued {
    schema: String,
    resident: ResidentPlot,
    challenge: CurrentMemberPayloadChallenge,
    owner_signature: Vec<u8>,
}

fn load(root: &Path) -> Result<Option<Issued>, String> {
    let path = root.join(PATH);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err("retained recording challenge is not a regular file".into()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("inspect recording challenge: {error}")),
    }
    let bytes = crate::durable_host::bounded_read(&path, MAX_BYTES)?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| format!("decode retained recording challenge: {error}"))
}

pub(super) fn retain(
    root: &Path,
    resident: &ResidentPlot,
    challenge: &CurrentMemberPayloadChallenge,
    signature: &[u8; 64],
) -> Result<(), String> {
    let bytes = serde_json::to_vec(&Issued {
        schema: SCHEMA.into(),
        resident: resident.clone(),
        challenge: challenge.clone(),
        owner_signature: signature.to_vec(),
    })
    .map_err(|error| format!("encode recording challenge: {error}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("recording challenge exceeds finite Owner custody".into());
    }
    crate::durable_host::write_bytes_atomic(&root.join(PATH), &bytes)
}

pub(super) fn recover(
    root: &Path,
    resident: &ResidentPlot,
    owner: &FederationPeer,
) -> Result<CurrentMemberPayloadChallenge, String> {
    let issued = load(root)?.ok_or("recording acceptance, attempt and challenge absent")?;
    let original = &issued.challenge.receiver;
    if issued.schema != SCHEMA
        || &issued.resident != resident
        || original.host_id != owner.host_id
        || original.verifying_key != owner.verifying_key
    {
        return Err("retained recording challenge differs from selected Owner or Source".into());
    }
    conduit_body::verify_current_member_payload_challenge(
        &issued.challenge,
        original,
        &issued.owner_signature,
    )
    .map_err(|error| format!("verify retained recording challenge: {error:?}"))?;
    Ok(issued.challenge)
}

pub(super) fn clear_matching(
    root: &Path,
    challenge: &CurrentMemberPayloadChallenge,
) -> Result<(), String> {
    if load(root)?.is_some_and(|issued| &issued.challenge == challenge) {
        fs::remove_file(root.join(PATH))
            .map_err(|error| format!("clear recording challenge: {error}"))?;
        fs::File::open(root.join("body"))
            .and_then(|directory| directory.sync_all())
            .map_err(|error| format!("sync cleared recording challenge: {error}"))?;
    }
    Ok(())
}
