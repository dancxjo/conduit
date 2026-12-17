//! Resident, effect-free endpointing from PCM Flow to complete clip Flow.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, MAXIMUM_PCM_CLIP_FRAMES,
    MAXIMUM_PCM_FRAMES_PER_BLOCK, PCM_FRAME_HEADER_ENCODED_LEN,
};
use conduit_core::{ConfigurationValue, PlannedGear};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId,
};
use conduit_tongues::{
    EnergyEndpoint, ENDPOINT_SAMPLE_RATE_HZ, SPEECH_ENDPOINT_DEFAULT_TRAILING_FRAMES,
    SPEECH_ENDPOINT_MAXIMUM_TRAILING_FRAMES, SPEECH_ENDPOINT_MINIMUM_TRAILING_FRAMES,
    SPEECH_ENDPOINT_TRAILING_FRAMES,
};

const PORT: PortId = PortId(0);
pub(super) const CLIP_BYTES: usize = 14
    + MAXIMUM_PCM_CLIP_FRAMES as usize * 2
    + (MAXIMUM_PCM_CLIP_FRAMES as usize).div_ceil(MAXIMUM_PCM_FRAMES_PER_BLOCK as usize)
        * (4 + PCM_FRAME_HEADER_ENCODED_LEN);

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::SPEECH_ENDPOINT_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct SpeechEndpointBack {
    endpoint: EnergyEndpoint,
    clip: Box<[u8]>,
    pending: usize,
    sent: bool,
}

impl SpeechEndpointBack {
    pub(super) const fn backing_bytes() -> usize {
        CLIP_BYTES + EnergyEndpoint::backing_bytes()
    }

    fn new(endpoint: EnergyEndpoint) -> Self {
        Self {
            endpoint,
            clip: vec![0; CLIP_BYTES].into_boxed_slice(),
            pending: 0,
            sent: false,
        }
    }

    pub(super) fn allocation_capacity(&self) -> usize {
        self.clip.len() + self.endpoint.allocation_capacity()
    }
}

impl<const PORTS: usize> StepBack<PORTS> for SpeechEndpointBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.pending != 0 {
            if !io.output_ready_for(PORT, self.pending as u32) {
                return StepOutcome::Await;
            }
            if io.send_prepared(PORT, self.pending as u32).is_err() {
                return fail(FailureCode::WorkBudgetExhausted);
            }
            self.sent = true;
            return StepOutcome::Progress;
        }
        let Some(input) = bytes.input(PORT) else {
            if !io.input_closed(PORT) {
                return StepOutcome::Await;
            }
            if io.consume_closed(PORT).is_err() {
                return fail(FailureCode::WorkBudgetExhausted);
            }
            self.endpoint.reset();
            return StepOutcome::Complete;
        };
        // One carrier is at most 2048 samples, including all local detector work.
        if io.consume_fuel(1).is_err() || io.consume(PORT).is_err() {
            return fail(FailureCode::WorkBudgetExhausted);
        }
        let Ok((source, payload)) = PcmFrameHeader::decode_frame(input) else {
            return fail(FailureCode::InvalidInput);
        };
        // A marked capture boundary abandons the incomplete utterance. Keep
        // unmarked clock changes subject to the endpoint's continuity checks.
        let mut restarted =
            [0; PCM_FRAME_HEADER_ENCODED_LEN + MAXIMUM_PCM_FRAMES_PER_BLOCK as usize * 2];
        let input = if source.discontinuity() {
            let Ok(restart) = PcmFrameHeader::new(
                source.representation(),
                source.sample_rate_hz(),
                source.layout(),
                source.frame_count(),
                source.clock_id(),
                source.start_frame(),
                false,
            ) else {
                return fail(FailureCode::InvalidInput);
            };
            let extent = PCM_FRAME_HEADER_ENCODED_LEN + payload.len();
            let Some(carrier) = restarted.get_mut(..extent) else {
                return fail(FailureCode::InvalidInput);
            };
            let (header, samples) = carrier.split_at_mut(PCM_FRAME_HEADER_ENCODED_LEN);
            header.copy_from_slice(&restart.encode());
            samples.copy_from_slice(payload);
            self.endpoint.reset();
            carrier
        } else {
            input
        };
        let mut encoded = Ok(0);
        let clip = &mut self.clip;
        if self
            .endpoint
            .push(input, |start, pcm, _| {
                // The 250 ms speech minimum exceeds one carrier's 128 ms extent,
                // so a carrier can publish at most one new window.
                let header = PcmFrameHeader::new(
                    PcmSampleRepresentation::Signed16LittleEndian,
                    ENDPOINT_SAMPLE_RATE_HZ,
                    PcmChannelLayout::Mono,
                    1,
                    source.clock_id(),
                    start,
                    false,
                );
                encoded = header.map_err(|_| ()).and_then(|header| {
                    conduit_audio::encode_contiguous_pcm_clip_into(header, pcm, clip)
                        .map_err(|_| ())
                });
            })
            .is_err()
        {
            return fail(FailureCode::InvalidInput);
        }
        let Ok(length) = encoded else {
            return fail(FailureCode::StorageExhausted);
        };
        self.pending = length;
        StepOutcome::Progress
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (self.sent && port == PORT).then(|| &self.clip[..self.pending])
    }

    fn step_committed(&mut self) {
        if self.sent {
            self.sent = false;
            self.pending = 0;
        }
    }

    fn cancel(&mut self) {
        self.sent = false;
        self.pending = 0;
        self.endpoint.reset();
    }
}

fn fail(code: FailureCode) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail: 0 })
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    super::speech_recognition_adapter_back::validate_realization(
        placement,
        conduit_std_offers::speech_endpoint_offer_ref(),
    )?;
    trailing_frames(placement)?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: CLIP_BYTES as u32,
        host_requests: 0,
        sign_items: 64,
        maximum_value_bytes: CLIP_BYTES as u32,
    })
}

fn trailing_frames(placement: &PlannedGear) -> Result<usize, String> {
    match placement.configuration.as_slice() {
        [] => Ok(SPEECH_ENDPOINT_DEFAULT_TRAILING_FRAMES as usize),
        [entry] if entry.key == SPEECH_ENDPOINT_TRAILING_FRAMES => match entry.value {
            ConfigurationValue::U64(
                frames @ SPEECH_ENDPOINT_MINIMUM_TRAILING_FRAMES
                    ..=SPEECH_ENDPOINT_MAXIMUM_TRAILING_FRAMES,
            ) => Ok(frames as usize),
            _ => Err("planned endpoint silence window is out of range".into()),
        },
        _ => Err("planned endpoint silence window configuration is malformed".into()),
    }
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    budget(placement)?;
    let endpoint = EnergyEndpoint::with_trailing_frames(trailing_frames(placement)?)
        .ok_or("planned endpoint silence window exceeds the clip limit")?;
    Ok(InstalledBack::SpeechEndpoint(SpeechEndpointBack::new(
        endpoint,
    )))
}

#[cfg(test)]
#[test]
fn endpoint_backing_matches_requested_preparation_storage() {
    let allocation = crate::allocation_probe::begin();
    let endpoint = SpeechEndpointBack::new(EnergyEndpoint::default());
    assert_eq!(
        allocation.finish_bytes(),
        SpeechEndpointBack::backing_bytes()
    );
    assert_eq!(
        endpoint.allocation_capacity(),
        SpeechEndpointBack::backing_bytes()
    );
}
