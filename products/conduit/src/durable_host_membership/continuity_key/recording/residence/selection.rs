//! Original producer Plan and Play facts retained before carrier signing.
use super::*;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct RecordingSelection {
    host: conduit_core::HostId,
    boot: conduit_core::BootId,
    origin: RecordingOrigin,
}

impl RecordingSelection {
    pub(super) fn new(
        context: RecordingContext<'_>,
        pending: &PendingRecordingSnapshot,
    ) -> Result<Self, String> {
        if !pending.matches_context(RecordingContext { ..context }) {
            return Err(
                "recording content differs from the independently selected producer".into(),
            );
        }
        Ok(Self {
            host: context.host.clone(),
            boot: context.boot.clone(),
            origin: RecordingOrigin {
                plan: context.plan.clone(),
                play: context.play.clone(),
                samples: pending.sample_count(),
            },
        })
    }

    pub(super) fn reopen(
        &self,
        actual: &HostAdvertisement,
        reference: &[u8],
        content: &str,
    ) -> Result<PendingRecordingSnapshot, String> {
        if self.host != actual.host_id || self.boot != actual.boot_id {
            return Err("unsigned recording belongs to a different producer Boot".into());
        }
        let context = RecordingContext {
            host: &self.host,
            boot: &self.boot,
            plan: &self.origin.plan,
            play: &self.origin.play,
        };
        let selected = BoundedResourceRef::decode(reference)
            .map_err(|error| format!("reopen unsigned recording reference: {error:?}"))?;
        let contract = ObservationContract::prepare()
            .map_err(|error| format!("prepare unsigned recording contract: {error:?}"))?;
        PendingRecordingSnapshot::recover(
            context,
            &contract,
            self.origin.samples,
            &selected,
            reference,
            content,
        )
        .map_err(|error| format!("reopen unsigned recording: {error:?}"))
    }
}
