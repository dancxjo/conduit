//! Private Owner signing custody, scoped to one installed Host and Body.
use super::{read_private_record, require_directory, sync_directory, OwnedStaging, MAX_BYTES};
use conduit_body::{BodyId, SpawnInvitationSecret};
use conduit_core::HostId;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, os::unix::fs::OpenOptionsExt, path::Path};

const SCHEMA: &str = "conduit.body/owner-continuity-key@1";
const PATH: &str = "owner-continuity-key.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerKey {
    schema: String,
    body: BodyId,
    host: HostId,
    secret: [u8; 32],
}

impl Drop for OwnerKey {
    fn drop(&mut self) {
        self.secret.fill(0);
    }
}

pub(in crate::durable_host) fn load_or_create_owner_key(
    root: &Path,
    body: &BodyId,
    host: &HostId,
) -> Result<SpawnInvitationSecret, String> {
    require_directory(root)?;
    let directory = root.join("body");
    require_directory(&directory)?;
    crate::durable_host::restrict_directory(&directory)?;
    let path = directory.join(PATH);
    match fs::symlink_metadata(&path) {
        Ok(_) => (),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut key = OwnerKey {
                schema: SCHEMA.into(),
                body: body.clone(),
                host: host.clone(),
                secret: [0; 32],
            };
            getrandom::fill(&mut key.secret).map_err(|_| "owner key randomness unavailable")?;
            let identity = crate::durable_host::fresh_identity("owner-key-stage", "private");
            let suffix = identity
                .rsplit('/')
                .next()
                .ok_or("owner key stage absent")?;
            let temporary = directory.join(format!("owner-key-{suffix}.tmp"));
            let file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temporary)
                .map_err(|_| "create private Owner key staging file failed")?;
            let mut staging = OwnedStaging {
                path: temporary,
                file,
            };
            let mut bytes =
                serde_json::to_vec(&key).map_err(|_| "encode private Owner key failed")?;
            let written = if bytes.len() as u64 > MAX_BYTES {
                Err("private Owner key exceeds finite bound")
            } else {
                staging
                    .file
                    .write_all(&bytes)
                    .and_then(|()| staging.file.sync_all())
                    .map_err(|_| "persist private Owner key staging file failed")
            };
            bytes.fill(0);
            written?;
            match fs::hard_link(&staging.path, &path) {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(_) => return Err("publish private Owner key failed".into()),
            }
        }
        Err(_) => return Err("inspect private Owner key failed".into()),
    }
    let retained: OwnerKey = read_private_record(&path)?;
    if retained.schema != SCHEMA || &retained.body != body || &retained.host != host {
        return Err("private Owner key differs from the installed Host and Body".into());
    }
    sync_directory(&directory)?;
    SpawnInvitationSecret::from_csprng_bytes(retained.secret)
        .map_err(|_| "invalid private Owner key".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn installed_owner_key_survives_reopen_with_exact_scope() {
        let root = std::env::temp_dir().join(crate::durable_host::fresh_identity(
            "recording-owner-key",
            "reopen",
        ));
        fs::create_dir_all(root.join("body")).unwrap();
        let body: BodyId = serde_json::from_str(r#""body/retained-owner""#).unwrap();
        let foreign: BodyId = serde_json::from_str(r#""body/foreign""#).unwrap();
        let host: HostId = "host/retained-owner".into();
        let peer = |boot: &str| {
            let runtime =
                conduit_std_host::StdHost::new_with_config(conduit_std_host::StdHostConfig {
                    host_id: host.clone(),
                    boot_id: boot.into(),
                    offer_generation: conduit_core::OfferGeneration(1),
                });
            let key = load_or_create_owner_key(&root, &body, &host).unwrap();
            runtime
                .prepare_startup_owner_identity_with_key(key)
                .unwrap()
                .peer()
                .clone()
        };
        let original = peer("boot/owner-initial");
        let reopened = peer("boot/owner-reopened");
        assert_eq!(reopened.host_id, original.host_id);
        assert_ne!(reopened.boot_id, original.boot_id);
        assert_eq!(reopened.verifying_key, original.verifying_key);
        assert!(load_or_create_owner_key(&root, &foreign, &host).is_err());
        assert!(load_or_create_owner_key(&root, &body, &"host/foreign".into()).is_err());

        let path = root.join("body").join(PATH);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(load_or_create_owner_key(&root, &body, &host).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
