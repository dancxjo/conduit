//! Local authenticated workset adoption without changing the owner Boot.
use super::body::{call, token, HostSource};
use super::{AuthenticatedWorksetRequest, DurableHostRuntime, Request, Response, PROTOCOL};
use crate::durable_host::workset_adoption::WorksetAdoptionRequest;
use std::path::Path;

impl DurableHostRuntime {
    pub(super) fn apply_running_workset(
        &mut self,
        authenticated: AuthenticatedWorksetRequest,
        expected_boot_id: &str,
        expected_generation: u64,
        request: WorksetAdoptionRequest,
    ) -> Result<serde_json::Value, String> {
        if super::terminal_attach::is_attached(self) {
            return Err("terminal-attachment-must-detach-before-adoption".into());
        }
        let HostSource::Body {
            owner,
            root,
            running,
        } = &mut self.host
        else {
            return Err("installed Host does not own a live Body session".into());
        };
        let ad = owner.host.advertisement();
        if ad.boot_id.as_str() != expected_boot_id || ad.offer_generation.0 != expected_generation {
            return Err(
                "workset approval differs from current owner Boot or offer generation".into(),
            );
        }
        if running.is_some() {
            return Err("workset adoption requires a retired Body Play".into());
        }
        let approval = request.into_approval(authenticated)?;
        let receipt = owner.adopt_current_workset(root, approval)?;
        serde_json::to_value(receipt).map_err(|error| error.to_string())
    }
}

pub(crate) fn adopt_running_workset(
    state: &Path,
    expected_boot_id: String,
    expected_offer_generation: u64,
    adoption: WorksetAdoptionRequest,
) -> Result<(), String> {
    let request = Request::BodyAdoptWorkset {
        protocol: PROTOCOL,
        token: token(state)?,
        expected_boot_id,
        expected_offer_generation,
        adoption,
    };
    match call(state, request)? {
        Response::BodyWorksetAdopted {
            protocol: PROTOCOL,
            receipt,
        } => {
            println!("{receipt}");
            Ok(())
        }
        Response::Refused { code, .. } => {
            Err(format!("Body owner refused workset adoption: {code}"))
        }
        _ => Err("Body owner returned the wrong workset response".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durable_host_control::handle;
    use conduit_body::BodyBiographyEvidence;
    use conduit_body_make::propose_checked_workset;
    use sha2::{Digest, Sha256};

    fn owner_truth(runtime: &DurableHostRuntime) -> serde_json::Value {
        let HostSource::Body { owner, .. } = &runtime.host else {
            panic!("expected installed owner");
        };
        owner.truth()
    }

    #[test]
    fn authenticated_workset_adoption_rejects_copied_and_stale_requests() {
        let (root, owner) = crate::durable_host::owner::service_workset_fixture();
        let mut runtime = DurableHostRuntime::new(
            "std/x86_64/computer".into(),
            "fixture".into(),
            conduit_std_host::StdHost::new(),
        );
        runtime.host = HostSource::Body {
            owner: Box::new(owner),
            root: root.clone(),
            running: None,
        };
        let original = owner_truth(&runtime);
        let biography: BodyBiographyEvidence =
            serde_json::from_value(original["biography"].clone()).unwrap();
        let proposal = propose_checked_workset(
            &biography.body,
            &biography.body_id,
            biography.body.workload_revision,
            biography.body.workset.plots()[..1].to_vec(),
            None,
        )
        .unwrap();
        let bytes = serde_json::to_string(&proposal).unwrap();
        let digest = format!("{:x}", Sha256::digest(bytes.as_bytes()));
        let ad = runtime.host.advertisement();
        let boot = ad.boot_id.as_str().to_owned();
        let generation = ad.offer_generation.0;
        let control_token = [7u8; 32];
        let request =
            |token: &[u8], expected_boot: &str, approved_digest: &str| Request::BodyAdoptWorkset {
                protocol: PROTOCOL,
                token: token.to_vec(),
                expected_boot_id: expected_boot.into(),
                expected_offer_generation: generation,
                adoption: WorksetAdoptionRequest {
                    proposal: bytes.clone(),
                    approve_sha256: approved_digest.into(),
                    source: None,
                    cohort: None,
                },
            };
        for (token, expected_boot, approved_digest, expected_code) in [
            (&[8u8; 32], boot.as_str(), digest.as_str(), "unauthorized"),
            (
                &control_token,
                "boot/stale",
                digest.as_str(),
                "current owner Boot",
            ),
            (&control_token, boot.as_str(), "unreviewed", "SHA-256"),
        ] {
            let response = handle(
                request(token, expected_boot, approved_digest),
                &control_token,
                &mut runtime,
            );
            let Response::Refused { code, .. } = response else {
                panic!("expected workset refusal");
            };
            assert!(code.contains(expected_code), "unexpected refusal {code}");
            assert_eq!(owner_truth(&runtime), original);
        }
        let response = handle(
            request(&control_token, &boot, &digest),
            &control_token,
            &mut runtime,
        );
        let Response::BodyWorksetAdopted { receipt, .. } = response else {
            let detail = serde_json::to_string(&response).unwrap();
            panic!("expected adoption, got {detail}");
        };
        assert_eq!(receipt["disposition"], "adopted-lulled");
        assert_eq!(
            receipt["workload_revision"].as_u64(),
            Some(biography.body.workload_revision + 1)
        );
        let adopted = owner_truth(&runtime);
        assert_eq!(
            adopted["biography"]["body_id"],
            original["biography"]["body_id"]
        );
        assert_eq!(
            adopted["biography"]["membership"],
            original["biography"]["membership"]
        );
        assert_eq!(adopted["biography"]["body"]["state"], "Lulled");
        assert!(adopted["realization"].is_null());
        assert!(matches!(
            handle(
                request(&control_token, &boot, &digest),
                &control_token,
                &mut runtime
            ),
            Response::Refused { .. }
        ));
        assert_eq!(owner_truth(&runtime), adopted);
        std::fs::remove_dir_all(root).unwrap();
    }
}
