//! Playback-profile conversion through the existing bounded converter.
use super::super::pcm_profile_conversion_back::{self, PcmProfileConversionHost};
use super::*;

fn output_capacity(lowered: &LoweredPlanFragment) -> usize {
    lowered
        .host_calls
        .iter()
        .filter(|operation| pcm_profile_conversion_back::handles(operation.contract_id.as_str()))
        .map(|operation| operation.binding.maximum_output_bytes as usize)
        .max()
        .unwrap_or(0)
}

pub(super) struct PreparedConversion {
    hosts: Vec<Option<PcmProfileConversionHost>>,
    output: Vec<u8>,
}

impl InstalledRemoteFragment {
    pub(super) fn pcm_conversion_preparation_bytes(
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
    ) -> Result<usize, String> {
        let capacity = output_capacity(lowered);
        if capacity == 0 {
            return Ok(0);
        }
        fragment
            .placements
            .len()
            .checked_mul(core::mem::size_of::<Option<PcmProfileConversionHost>>())
            .and_then(|bytes| bytes.checked_add(capacity))
            .ok_or_else(|| "remote PCM conversion backing overflow".into())
    }

    pub(crate) fn prepare_pcm_conversion(&mut self, fragment: &PlanFragment) {
        let capacity = output_capacity(&self.lowered);
        self.pcm_conversion = (capacity > 0).then(|| PreparedConversion {
            hosts: pcm_profile_conversion_back::prepare_hosts(fragment),
            output: Vec::with_capacity(capacity),
        });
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
        if !pcm_profile_conversion_back::handles(operation.contract_id.as_str()) {
            return Ok(false);
        }
        let Some(prepared) = &mut self.pcm_conversion else {
            return Err("remote PCM conversion has no admitted workspace".into());
        };
        let host = prepared
            .hosts
            .get_mut(usize::from(request.node.0))
            .and_then(Option::as_mut)
            .ok_or("remote PCM conversion has no exact admitted state")?;
        host.complete(
            &mut self.scheduler,
            request,
            &mut prepared.output,
            operation.binding.maximum_output_bytes,
        )?;
        Ok(true)
    }
}
