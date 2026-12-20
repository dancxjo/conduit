//! Dispatch a protected Patchbay interaction through the Body owner's receiver.

use super::{HostCallRequest, InstalledRemoteFragment};
use crate::body_execution::PatchbayInteractionHost;

impl InstalledRemoteFragment {
    pub(crate) fn complete_admitted_patchbay_interaction(
        &mut self,
        request: HostCallRequest,
        owner: &mut dyn PatchbayInteractionHost,
    ) -> Result<bool, String> {
        let contract = self.host_request_view(request)?.contract_id;
        if contract.as_str() != super::super::patchbay_interaction_factory::OPERATION {
            return Ok(false);
        }
        super::super::patchbay_interaction_factory::complete(&mut self.scheduler, request, owner)?;
        Ok(true)
    }
}
