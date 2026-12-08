//! Explicit finite producer selection. Membership and storage authority are
//! checked separately against the current admitted member and the selected Back.
use conduit_core::{ActivePlayId, BootId, HostId, PlanId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    schema: String,
    host_id: HostId,
    boot_id: BootId,
    plan_id: PlanId,
    active_play_id: ActivePlayId,
    samples: u16,
}

#[cfg(target_os = "linux")]
impl Selection {
    pub(super) fn load(path: &std::path::Path) -> Result<Self, String> {
        let bytes = crate::durable_host::bounded_read(path, 4096)?;
        serde_json::from_slice(&bytes)
            .map_err(|error| format!("recording producer selection: {error}"))
    }

    pub(super) fn prepare(&self) -> Result<conduit_std_host::RecordingSelection, String> {
        if self.schema != "conduit.environment/recording-producer@1" {
            return Err("unknown recording producer selection schema".into());
        }
        let contract = conduit_dht11_observation::ObservationContract::prepare()
            .map_err(|error| format!("recording producer observation contract: {error:?}"))?;
        conduit_std_host::RecordingSelection::new(
            self.host_id.clone(),
            self.boot_id.clone(),
            self.plan_id.clone(),
            self.active_play_id.clone(),
            contract,
            usize::from(self.samples),
        )
    }
}
