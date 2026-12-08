//! Funded read preparation for two separately authorized original snapshots.
use super::{
    prepare_capture, provider_preparation_bytes, CapturedSnapshotSelection,
    CheckedEnvironmentRecordingHistory, PreparedEnvironmentRecordingHistorySource,
};
use conduit_dht11_observation::{reported_generation::pair, ObservationContract};

/// Requested backing for both captured inputs, validation and pair encoding.
/// The installed caller separately funds the worker and ObservationContract.
pub fn pair_provider_preparation_bytes(contract: &ObservationContract) -> Result<usize, String> {
    provider_preparation_bytes(contract)?
        .checked_mul(2)
        .and_then(|bytes| bytes.checked_add(pair::encoding_preparation_backing_bound(contract)?))
        .and_then(|bytes| {
            bytes.checked_add(core::mem::size_of::<
                PreparedEnvironmentRecordingHistorySource,
            >())
        })
        .ok_or_else(|| "paired environment recording capture preparation backing overflow".into())
}

/// Called inside funded IMAGE preparation. The two read selections must be
/// independently held by the same current Host and Boot. Producer scope
/// remains data checked against each original recording.
pub fn prepare_pair_capture(
    contract: &ObservationContract,
    parameters: [&CheckedEnvironmentRecordingHistory<'_>; 2],
    captures: [CapturedSnapshotSelection<'_>; 2],
) -> Result<PreparedEnvironmentRecordingHistorySource, String> {
    let [first, second] = captures;
    if first.selected.host != second.selected.host || first.selected.boot != second.selected.boot {
        return Err("paired recording reads require the same current Host and Boot".into());
    }
    if parameters[0].producer[0] == parameters[1].producer[0]
        || (first.reference.identity, first.reference.lifetime.version)
            == (second.reference.identity, second.reference.lifetime.version)
    {
        return Err("paired recording requires distinct producers and originals".into());
    }
    let first = prepare_capture(contract, parameters[0], first)?;
    let second = prepare_capture(contract, parameters[1], second)?;
    let bytes = pair::encode([&first.frozen, &second.frozen], contract)
        .map_err(|why| format!("paired recording capture: {why:?}"))?;
    if bytes.len() > 16 * 1024 {
        return Err("paired recording exceeds the existing worker result profile".into());
    }
    Ok(PreparedEnvironmentRecordingHistorySource {
        frozen: bytes.into_boxed_slice(),
    })
}
