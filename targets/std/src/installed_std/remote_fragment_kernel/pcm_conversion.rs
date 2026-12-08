//! Playback-profile conversion through the existing bounded converter.
use super::super::pcm_profile_conversion_back::{self, PcmProfileConversionHost};
use super::*;

fn uses_pcm_conversion(lowered: &LoweredPlanFragment) -> bool {
    lowered
        .host_calls
        .iter()
        .any(|operation| operation.contract_id.as_str() == pcm_profile_conversion_back::HOST_CALL)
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
        if !uses_pcm_conversion(lowered) {
            return Ok(0);
        }
        fragment
            .placements
            .len()
            .checked_mul(core::mem::size_of::<Option<PcmProfileConversionHost>>())
            .and_then(|bytes| {
                bytes.checked_add(
                    conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES as usize,
                )
            })
            .ok_or_else(|| "remote PCM conversion backing overflow".into())
    }

    pub(crate) fn prepare_pcm_conversion(&mut self, fragment: &PlanFragment) {
        self.pcm_conversion = uses_pcm_conversion(&self.lowered).then(|| PreparedConversion {
            hosts: pcm_profile_conversion_back::prepare_hosts(fragment),
            output: Vec::with_capacity(
                conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES as usize,
            ),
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
            .ok_or("remote PCM request has no exact lowered operation")?;
        if operation.contract_id.as_str() != pcm_profile_conversion_back::HOST_CALL {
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
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote PCM conversion input: {error:?}"))?;
        let outcome = match host.convert(input, &mut prepared.output) {
            Ok(()) => {
                let value = self
                    .scheduler
                    .store_host_value(&prepared.output)
                    .map_err(|error| format!("store remote converted PCM: {error:?}"))?;
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(
                        BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                            .map_err(|error| format!("bound remote converted PCM: {error:?}"))?,
                    ),
                    failure: None,
                }
            }
            Err(failure) => HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(failure),
            },
        };
        self.complete_host_call(request, outcome)?;
        Ok(true)
    }
}
