//! Dispatch exact resident speech Host Calls to their prepared Ryan sessions.
use super::*;
use crate::native_model_backing::ryan_provider::RyanBodyProvider;
use sha2::{Digest, Sha256};

pub(super) use crate::installed_std::ryan_speech_host::complete;
pub(in crate::installed_std::body_kernel) use crate::installed_std::ryan_speech_host::Sessions;

impl BodyKernel<'_> {
    pub(crate) fn prepare_ryan(
        &mut self,
        plots: &[BodyPlotPlan],
        provider: Option<&RyanBodyProvider>,
    ) -> Result<(), String> {
        for fragment in plots.iter().flat_map(|plot| &plot.plan.fragments) {
            for placement in &fragment.placements {
                if placement.implementation_id.as_str()
                    != conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
                {
                    continue;
                }
                let provider =
                    provider.ok_or("Body selected Ryan without an initialized voice provider")?;
                let node = self
                    .partitions
                    .iter()
                    .find(|part| {
                        part.plan_id == fragment.plan_id && part.fragment_id == fragment.fragment_id
                    })
                    .and_then(|part| part.node_for_placement(&placement.placement_id))
                    .ok_or("Body Ryan placement was not lowered")?;
                let clock = Sha256::digest(placement.placement_id.as_str().as_bytes());
                let clock = u64::from_le_bytes(clock[..8].try_into().expect("clock digest"));
                self.ryan.push((node, provider.start(placement, clock)?));
            }
        }
        Ok(())
    }
}
