//! Naming against a stopped installed owner and its separately provisioned verifier.
use super::{emit, state};
use conduit_body::{BodyId, BodyLifecycleSession, BodyRenameRequest, BODY_RENAME_REQUEST_SCHEMA};
use conduit_core::{BootId, HostId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const PIN_SCHEMA: &str = "conduit.body/installed-rename-verifier@1";
const PIN_FILE: &str = "body/rename-verifier.json";
const MAXIMUM_DOCUMENT_BYTES: u64 = 4096;

#[derive(Debug, clap::Subcommand)]
pub(crate) enum Command {
    /// Select the operator's public verifier for the exact stopped Body.
    Provision {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        body_id: String,
        #[arg(long)]
        public_key: PathBuf,
        #[arg(long)]
        expected_sha256: String,
    },
    /// Read the exact stopped owner basis for an offline signing operation.
    Basis {
        #[arg(long)]
        state_dir: PathBuf,
    },
    /// Sign a rename on the operator's machine without contacting the owner.
    Sign {
        #[arg(long)]
        basis: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long)]
        attribution: String,
        #[arg(long)]
        owner_key_file: PathBuf,
    },
    /// Verify a signed request and commit it through the owner transaction.
    Commit {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        request: PathBuf,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Basis {
    body_id: BodyId,
    host_id: HostId,
    boot_id: BootId,
    expected_sequence: u64,
}

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    schema: String,
    body_id: BodyId,
    owner_key: [u8; 32],
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = super::super::bounded_read(path, MAXIMUM_DOCUMENT_BYTES)?;
    serde_json::from_slice(&bytes).map_err(|error| format!("installed rename document: {error}"))
}

fn stopped_owner(
    directory: &Path,
    operation: impl FnOnce(&Path, Basis, BodyLifecycleSession) -> Result<(), String>,
) -> Result<(), String> {
    let root = directory
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let _owner = super::super::owner_lock::acquire(&root)?;
    let _body = super::super::owner_lock::body(&root)?;
    let evidence = state::load(&root)?.ok_or("installed owner has no retained Body")?;
    if evidence.body.state != conduit_body::BodyState::Lulled {
        return Err("installed rename requires a Lulled Body".into());
    }
    let installation = super::super::read_installation(&root.join("installation.json"))?;
    let mut current = evidence
        .membership
        .parts
        .iter()
        .filter_map(|part| part.current.as_ref())
        .filter(|current| current.host_id.as_str() == installation.host_id);
    let current_owner = current
        .next()
        .ok_or("installed owner has no current retained Boot")?;
    if current.next().is_some() {
        return Err("installed owner has ambiguous retained Boots".into());
    }
    let basis = Basis {
        body_id: evidence.body_id.clone(),
        host_id: current_owner.host_id.clone(),
        boot_id: current_owner.boot_id.clone(),
        expected_sequence: evidence.last_sequence(),
    };
    let session = BodyLifecycleSession::open_admitted(evidence, &basis.host_id, &basis.boot_id)
        .map_err(|error| format!("open stopped Body: {error:?}"))?;
    operation(&root, basis, session)
}

pub(crate) fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Basis { state_dir } => stopped_owner(&state_dir, |_, basis, _| {
            emit(&serde_json::to_value(basis).map_err(|error| error.to_string())?)
        }),
        Command::Provision {
            state_dir,
            body_id,
            public_key,
            expected_sha256,
        } => {
            let owner_key = crate::body_rename::read_key(&public_key)?;
            let actual = format!("{:x}", Sha256::digest(owner_key));
            if owner_key == [0; 32] || actual != expected_sha256 {
                return Err("rename verifier differs from approved fingerprint".into());
            }
            stopped_owner(&state_dir, |root, basis, _| {
                if basis.body_id.as_str() != body_id {
                    return Err("rename verifier belongs to another Body".into());
                }
                let pin = Pin {
                    schema: PIN_SCHEMA.into(),
                    body_id: basis.body_id,
                    owner_key,
                };
                let path = root.join(PIN_FILE);
                match std::fs::symlink_metadata(&path) {
                    Ok(metadata) if metadata.is_file() && read::<Pin>(&path)? == pin => {}
                    Ok(_) => return Err("a different rename verifier is already selected".into()),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        super::super::write_json_atomic(&path, &pin)?;
                    }
                    Err(error) => return Err(error.to_string()),
                }
                emit(&serde_json::json!({"body_id":pin.body_id,"verifier_sha256":actual}))
            })
        }
        Command::Sign {
            basis,
            name,
            attribution,
            owner_key_file,
        } => {
            let basis: Basis = read(&basis)?;
            let mut nonce = [0; 32];
            getrandom::fill(&mut nonce).map_err(|_| "rename request randomness unavailable")?;
            let mut request = BodyRenameRequest {
                schema: BODY_RENAME_REQUEST_SCHEMA.into(),
                body_id: basis.body_id,
                host_id: basis.host_id,
                boot_id: basis.boot_id,
                expected_sequence: basis.expected_sequence,
                nonce,
                new_name: name,
                attribution,
                signature: Vec::new(),
            };
            let mut seed = crate::body_rename::read_key(&owner_key_file)?;
            request.sign(&seed);
            seed.fill(0);
            emit(&serde_json::to_value(request).map_err(|error| error.to_string())?)
        }
        Command::Commit { state_dir, request } => {
            let request: BodyRenameRequest = read(&request)?;
            stopped_owner(&state_dir, |root, basis, mut session| {
                let path = root.join(PIN_FILE);
                if !std::fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
                    return Err("installed Body rename verifier is not provisioned".into());
                }
                let pin: Pin = read(&path)?;
                if pin.schema != PIN_SCHEMA || pin.body_id != basis.body_id {
                    return Err("installed rename verifier differs from the current Body".into());
                }
                let authorized = request.authorize(&pin.owner_key).map_err(|error| {
                    format!("installed rename authorization refused: {error:?}")
                })?;
                let result = session
                    .rename(&authorized, &basis.host_id, &basis.boot_id)
                    .map_err(|error| format!("installed rename refused: {error:?}"))?;
                if result.changed {
                    let execution = state::execution(root)?;
                    let admissions = state::admissions(root, &basis.body_id)?;
                    state::retain_session(
                        root,
                        &mut session,
                        execution.as_ref(),
                        admissions.as_ref(),
                        None,
                        None,
                    )?;
                }
                emit(&serde_json::to_value(result).map_err(|error| error.to_string())?)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_rename_requires_pinned_signer_and_keeps_workset_and_body() {
        let (root, _owner) = super::super::service_workset_fixture();
        let initial = state::load(&root).unwrap().unwrap();
        let mut request = {
            let host = initial
                .membership
                .parts
                .iter()
                .find_map(|part| part.current.as_ref())
                .unwrap();
            BodyRenameRequest {
                schema: BODY_RENAME_REQUEST_SCHEMA.into(),
                body_id: initial.body_id.clone(),
                host_id: host.host_id.clone(),
                boot_id: host.boot_id.clone(),
                expected_sequence: initial.last_sequence(),
                nonce: [3; 32],
                new_name: "Fixture renamed".into(),
                attribution: "Fixture operator".into(),
                signature: Vec::new(),
            }
        };
        let request_file = root.join("test-rename.json");
        let commit = || {
            run(Command::Commit {
                state_dir: root.clone(),
                request: request_file.clone(),
            })
        };
        // RFC 8032 test vector 1.
        let seed_file = root.join("fixture-seed");
        let public_file = root.join("fixture-public");
        std::fs::write(
            &seed_file,
            "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
        )
        .unwrap();
        std::fs::write(
            &public_file,
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
        )
        .unwrap();
        let signer = crate::body_rename::read_key(&seed_file).unwrap();
        request.sign(&signer);
        super::super::super::write_json_atomic(&request_file, &request).unwrap();
        assert!(commit().unwrap_err().contains("not provisioned"));

        let expected_sha256 = format!(
            "{:x}",
            Sha256::digest(crate::body_rename::read_key(&public_file).unwrap())
        );
        let provision = |fingerprint| {
            run(Command::Provision {
                state_dir: root.clone(),
                body_id: initial.body_id.as_str().to_owned(),
                public_key: public_file.clone(),
                expected_sha256: fingerprint,
            })
        };
        assert!(provision("incorrect".into()).is_err());
        provision(expected_sha256.clone()).unwrap();
        provision(expected_sha256).unwrap();
        let mut wrong = request.clone();
        wrong.sign(&[8; 32]);
        super::super::super::write_json_atomic(&request_file, &wrong).unwrap();
        assert!(commit().unwrap_err().contains("authorization refused"));
        assert_eq!(state::load(&root).unwrap().unwrap(), initial);
        super::super::super::write_json_atomic(&request_file, &request).unwrap();
        commit().unwrap();
        let renamed = state::load(&root).unwrap().unwrap();
        assert_eq!(renamed.friendly_name, "Fixture renamed");
        assert_eq!(renamed.body, initial.body);
        assert_eq!(renamed.membership, initial.membership);
        commit().unwrap();
        assert_eq!(state::load(&root).unwrap().unwrap(), renamed);
        std::fs::remove_dir_all(root).unwrap();
    }
}
