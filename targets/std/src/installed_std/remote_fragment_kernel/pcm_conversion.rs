//! One preallocated conversion buffer for a funded fragment's selected PCM nodes.
use super::super::pcm_profile_conversion_back::{self, PcmProfileConversionHost};
use super::InstalledRemoteFragment;
use conduit_core::PlanFragment;
use conduit_kernel::scheduler::HostCallRequest;

#[derive(Default)]
pub(super) struct Conversion {
    hosts: Vec<Option<PcmProfileConversionHost>>,
    output: Vec<u8>,
}

fn selected(fragment: &PlanFragment) -> bool {
    fragment.placements.iter().any(|placement| {
        placement.implementation_id.as_str() == conduit_std_offers::AUDIO_CONVERT_PCM_IMPLEMENTATION
    })
}

impl InstalledRemoteFragment {
    pub(crate) fn pcm_conversion_backing_bytes(fragment: &PlanFragment) -> Result<usize, String> {
        if !selected(fragment) {
            return Ok(0);
        }
        core::mem::size_of::<Option<PcmProfileConversionHost>>()
            .checked_mul(fragment.placements.len())
            .and_then(|bytes| {
                bytes.checked_add(
                    conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES as usize,
                )
            })
            .ok_or_else(|| "remote PCM conversion preparation backing overflow".into())
    }

    pub(crate) fn prepare_pcm_conversion(&mut self, fragment: &PlanFragment) {
        if selected(fragment) {
            self.pcm_conversion = Conversion {
                hosts: pcm_profile_conversion_back::prepare_hosts(fragment),
                output: Vec::with_capacity(
                    conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES as usize,
                ),
            };
        }
    }

    pub(crate) fn complete_pcm_conversion_host_call(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|operation| operation.node == request.node && operation.call == request.call)
            .ok_or("remote PCM conversion request has no exact lowered operation")?;
        if operation.contract_id.as_str() != pcm_profile_conversion_back::HOST_CALL {
            return Ok(false);
        }
        let host = self
            .pcm_conversion
            .hosts
            .get_mut(usize::from(request.node.0))
            .and_then(Option::as_mut)
            .ok_or("remote PCM conversion request has no exact funded state")?;
        host.complete(
            &mut self.scheduler,
            request,
            &mut self.pcm_conversion.output,
        )?;
        Ok(true)
    }
}
