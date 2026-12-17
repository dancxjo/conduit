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
