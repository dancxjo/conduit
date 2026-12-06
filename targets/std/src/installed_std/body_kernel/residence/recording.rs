//! Prepare one exact recording Back and its selected file Host Call.
use super::*;

pub(in crate::installed_std::body_kernel) fn prepare_recording<'a>(
    identity: &KernelIdentityMap,
    placement: &conduit_core::PlannedGear,
    context: ResidenceContext<'a, '_>,
) -> Result<
    (
        super::super::super::json_snapshot_host::JsonSnapshotHost<'a>,
        InstalledBack,
        conduit_dht11_observation::recording_publication::RecordingCommitObserver,
    ),
    String,
> {
    let owner = context.owner;
    if owner.software_for(placement).is_none()
        || owner.configuration_for(placement) != Some(placement.configuration.as_slice())
    {
        return Err("recording placement differs from initialized custody".into());
    }
    let selected = context
        .selection
        .json_snapshot
        .ok_or("recording directory custody absent")?;
    let producer = owner
        .recording()
        .ok_or("recording producer custody absent")?;
    super::super::super::json_snapshot_host::JsonSnapshotHost::prepare_recording(
        identity,
        placement,
        selected,
        selected.base_id().as_str(),
        producer,
        context.selection.recording_recovery_digest,
    )
}
