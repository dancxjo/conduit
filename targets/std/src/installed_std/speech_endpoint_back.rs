//! Fund the ordinary request driver and one retained utterance for each endpoint.
use super::back::{BackBudget, BackFactory, InstalledBack};
use super::recognized_turn_commit_back::RecognizedTurnCommitBack;
use conduit_core::{PlanFragment, PlannedGear};
use conduit_tongues::{EndpointAdmission, QueuedEnergyEndpoint};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::SPEECH_ENDPOINT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

const INPUT_BYTES: u32 =
    conduit_audio::MAXIMUM_PCM_FRAME_BYTES + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32;
const OUTPUT_BYTES: usize = conduit_audio::MAXIMUM_PCM_CLIP_BYTES;

pub(super) struct SpeechEndpointHost {
    endpoint: QueuedEnergyEndpoint,
    encoded: Box<[u8]>,
}

impl SpeechEndpointHost {
    fn new(gear: &PlannedGear) -> Result<Self, String> {
        Ok(Self {
            endpoint: QueuedEnergyEndpoint::new(trailing_frames(gear)?)
                .ok_or("unsupported endpoint silence interval")?,
            encoded: vec![0; OUTPUT_BYTES].into_boxed_slice(),
        })
    }

    pub(super) fn execute(&mut self, input: &[u8]) -> Result<Option<&[u8]>, String> {
        match self
            .endpoint
            .push(input)
            .map_err(|error| format!("endpoint PCM input: {error:?}"))?
        {
            EndpointAdmission::Accepted => {}
            EndpointAdmission::Full => return Err("endpoint invoked with a retained output".into()),
        }
        let Some(window) = self.endpoint.pending() else {
            return Ok(None);
        };
        let extent = window
            .encode_clip_into(&mut self.encoded)
            .map_err(|error| format!("encode endpoint clip: {error:?}"))?;
        let (clock, start) = (window.clock, window.start_frame);
        assert!(self.endpoint.acknowledge(clock, start));
        Ok(Some(&self.encoded[..extent]))
    }
}

/// The hosted entry resolves both finite and continuous capture geometry
/// through the exact speech Host Call selected by the Plan.
pub(super) struct SpeechWindowHosts {
    finite: Vec<Option<super::speech_recognition_adapter_back::SpeechWindowToClipHost>>,
    continuous: Vec<Option<SpeechEndpointHost>>,
}

impl SpeechWindowHosts {
    pub(super) fn prepare(fragment: &PlanFragment) -> Result<Self, String> {
        Ok(Self {
            finite: super::speech_recognition_adapter_back::prepare_window_hosts(fragment),
            continuous: prepare_hosts(fragment)?,
        })
    }

    pub(super) fn execute(
        &mut self,
        contract: &str,
        node: usize,
        input: &[u8],
    ) -> Result<Option<&[u8]>, String> {
        use conduit_std_offers::{
            SPEECH_ENDPOINT_OPERATION, SPEECH_WINDOW_CLOSE_OPERATION, SPEECH_WINDOW_PUSH_OPERATION,
        };

        if contract == SPEECH_ENDPOINT_OPERATION {
            return self
                .continuous
                .get_mut(node)
                .and_then(Option::as_mut)
                .ok_or_else(|| "speech endpoint request has no admitted host".to_string())?
                .execute(input);
        }
        let host = self
            .finite
            .get_mut(node)
            .and_then(Option::as_mut)
            .ok_or_else(|| "speech-window request has no admitted host".to_string())?;
        match contract {
            SPEECH_WINDOW_CLOSE_OPERATION => host.close().map(Some),
            SPEECH_WINDOW_PUSH_OPERATION => host.push(input).map(|()| None),
            _ => Err("unknown speech-window Host Call".into()),
        }
    }
}

fn selected(gear: &PlannedGear) -> bool {
    gear.implementation_id.as_str() == conduit_std_offers::SPEECH_ENDPOINT_STD_IMPLEMENTATION
}

pub(super) fn prepare_hosts(
    fragment: &PlanFragment,
) -> Result<Vec<Option<SpeechEndpointHost>>, String> {
    if !fragment.placements.iter().any(selected) {
        return Ok(Vec::new());
    }
    fragment
        .placements
        .iter()
        .map(|gear| {
            selected(gear)
                .then(|| SpeechEndpointHost::new(gear))
                .transpose()
        })
        .collect()
}

pub(super) fn owned_backing_bytes(fragment: &PlanFragment) -> Result<usize, String> {
    let active = fragment
        .placements
        .iter()
        .filter(|gear| selected(gear))
        .count();
    if active == 0 {
        return Ok(0);
    }
    fragment
        .placements
        .len()
        .checked_mul(core::mem::size_of::<Option<SpeechEndpointHost>>())
        .and_then(|table| {
            active
                .checked_mul(QueuedEnergyEndpoint::backing_bytes() + OUTPUT_BYTES)
                .and_then(|storage| table.checked_add(storage))
        })
        .ok_or_else(|| "speech endpoint backing overflow".into())
}

fn trailing_frames(placement: &PlannedGear) -> Result<usize, String> {
    use conduit_tongues::{
        DEFAULT_TRAILING_SILENCE_FRAMES, MAX_TRAILING_SILENCE_FRAMES, MIN_TRAILING_SILENCE_FRAMES,
        TRAILING_SILENCE_FRAMES,
    };
    match placement.configuration.as_slice() {
        [] => Ok(DEFAULT_TRAILING_SILENCE_FRAMES as usize),
        [field] if field.key == TRAILING_SILENCE_FRAMES => match field.value {
            conduit_core::ConfigurationValue::U64(
                count @ MIN_TRAILING_SILENCE_FRAMES..=MAX_TRAILING_SILENCE_FRAMES,
            ) => Ok(count as usize),
            _ => Err("endpoint trailing silence outside admitted bounds".into()),
        },
        _ => Err("invalid endpoint configuration".into()),
    }
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    trailing_frames(placement)?;
    let offer = conduit_std_offers::speech_endpoint_std_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.host_calls != offer.host_calls
    {
        return Err("planned speech endpoint differs from installed realization".into());
    }
    Ok(())
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: INPUT_BYTES + OUTPUT_BYTES as u32,
        host_requests: 1,
        sign_items: 32,
        maximum_value_bytes: OUTPUT_BYTES as u32,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    Ok(InstalledBack::RecognizedTurnCommit(
        RecognizedTurnCommitBack::new(INPUT_BYTES),
    ))
}

#[cfg(test)]
pub(crate) use tests::run_pcm_endpoint;
#[cfg(test)]
#[path = "speech_endpoint_tests.rs"]
mod tests;
