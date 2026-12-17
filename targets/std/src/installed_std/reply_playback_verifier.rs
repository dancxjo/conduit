//! Verify the selected speaker's receipt against the PCM on a separate Cord.
use super::{
    audio_stream_budget::AudioStreamBudget,
    back::{BackBudget, BackFactory, InstalledBack},
};
use conduit_audio::{
    ObservedPcmDrain, PcmChannelLayout, PcmFrameHeader, PcmReplyEvent, PcmSampleRepresentation,
    ReplyPlaybackCompletion,
};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, HostedValueStore, PortId,
};
use sha2::{Digest, Sha256};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::REPLY_PLAYBACK_VERIFIER_IMPLEMENTATION,
    budget,
    prepare,
};

const AUDIO: PortId = PortId(0);
const OBSERVED: PortId = PortId(1);
const VERIFIED: PortId = PortId(0);

pub(super) struct Verifier {
    work: AudioStreamBudget,
    remaining: u32,
    reply: u64,
    frames: u64,
    blocks: u32,
    pcm: Sha256,
    awaiting_receipt: bool,
    audio_closed: bool,
    observed_closed: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for Verifier {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.awaiting_receipt {
            if let Some(value) = io.input(OBSERVED) {
                let actual = bytes
                    .input(OBSERVED)
                    .and_then(|bytes| ReplyPlaybackCompletion::decode(bytes).ok());
                if actual != Some(self.expected_receipt()) {
                    return fail(FailureCode::InvalidInput, 1);
                }
                if !io.output_ready_for(VERIFIED, value.byte_len) {
                    return StepOutcome::Await;
                }
                let Some(next) = self.reply.checked_add(1) else {
                    return fail(FailureCode::IdentityCapacityExhausted, 1);
                };
                io.consume(OBSERVED)
                    .expect("received matching reply receipt");
                io.send(VERIFIED, value).expect("ready verified receipt");
                self.reply = next;
                self.frames = 0;
                self.blocks = 0;
                self.pcm = Sha256::new();
                self.awaiting_receipt = false;
                return StepOutcome::Progress;
            }
            if io.input_closed(OBSERVED) {
                return fail(FailureCode::InvalidLifecycle, 1);
            }
            return StepOutcome::Await;
        }

        if io.input(AUDIO).is_some() {
            if self.observed_closed || self.remaining == 0 {
                return fail(
                    if self.observed_closed {
                        FailureCode::InvalidLifecycle
                    } else {
                        FailureCode::WorkBudgetExhausted
                    },
                    2,
                );
            }
            let event = bytes
                .input(AUDIO)
                .and_then(|bytes| PcmReplyEvent::decode(bytes).ok());
            match event {
                Some(PcmReplyEvent::Completed { reply }) if reply == self.reply => {
                    self.awaiting_receipt = true;
                }
                Some(PcmReplyEvent::Frame { reply, encoded }) if reply == self.reply => {
                    let Ok((header, payload)) = PcmFrameHeader::decode_frame(encoded) else {
                        return fail(FailureCode::InvalidInput, 2);
                    };
                    if header.start_frame != self.frames
                        || header.discontinuity
                        || header.frame_count == 0
                        || header.layout != PcmChannelLayout::StereoLeftRight
                        || header.representation != PcmSampleRepresentation::Signed16LittleEndian
                    {
                        return fail(FailureCode::InvalidInput, 3);
                    }
                    if let Err(reason) = self.work.frame(encoded) {
                        return StepOutcome::Fail(reason);
                    }
                    self.frames += u64::from(header.frame_count);
                    self.blocks += 1;
                    self.pcm.update(payload);
                }
                _ => return fail(FailureCode::InvalidInput, 4),
            }
            self.remaining -= 1;
            io.consume(AUDIO).expect("observed PCM reply input");
            return StepOutcome::Progress;
        }

        if !self.audio_closed && io.input_closed(AUDIO) {
            if self.blocks != 0 {
                return fail(FailureCode::InvalidLifecycle, 3);
            }
            io.consume_closed(AUDIO)
                .expect("observed reply PCM closure");
            self.audio_closed = true;
            return StepOutcome::Progress;
        }
        if self.audio_closed && io.input(OBSERVED).is_some() {
            return fail(FailureCode::InvalidInput, 5);
        }
        if !self.observed_closed && io.input_closed(OBSERVED) {
            io.consume_closed(OBSERVED)
                .expect("observed reply receipt closure");
            self.observed_closed = true;
            return StepOutcome::Progress;
        }
        if self.audio_closed && self.observed_closed {
            StepOutcome::Complete
        } else {
            StepOutcome::Await
        }
    }
}

impl Verifier {
    fn expected_receipt(&self) -> ReplyPlaybackCompletion {
        if self.blocks == 0 {
            ReplyPlaybackCompletion::Empty { reply: self.reply }
        } else {
            ReplyPlaybackCompletion::Drained {
                reply: self.reply,
                observed: ObservedPcmDrain {
                    frames: self.frames,
                    blocks: self.blocks,
                    pcm_sha256: self.pcm.clone().finalize().into(),
                },
            }
        }
    }
}

fn fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

fn configured(placement: &PlannedGear) -> Result<AudioStreamBudget, String> {
    let offer = conduit_std_offers::reply_playback_verifier_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.semantic_contract != offer.semantic_contract
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
    {
        return Err("planned reply verifier differs from its exact installed Back".into());
    }
    AudioStreamBudget::from_placement(placement)
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    configured(placement)?;
    Ok(BackBudget {
        value_items: 0,
        value_bytes: 0,
        host_requests: 0,
        sign_items: 8,
        maximum_value_bytes: conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_INPUT_BYTES,
    })
}

fn prepare(placement: &PlannedGear, _: &mut HostedValueStore) -> Result<InstalledBack, String> {
    let work = configured(placement)?;
    Ok(InstalledBack::ReplyPlaybackVerifier(Verifier {
        work,
        remaining: work.blocks,
        reply: 0,
        frames: 0,
        blocks: 0,
        pcm: Sha256::new(),
        awaiting_receipt: false,
        audio_closed: false,
        observed_closed: false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::ValueRef;

    #[test]
    fn verification_rejects_a_digest_mismatch_and_waits_for_output_space() {
        let mut verifier = Verifier {
            work: AudioStreamBudget::playback_for_test(),
            remaining: 4,
            reply: 2,
            frames: 1,
            blocks: 1,
            pcm: Sha256::new(),
            awaiting_receipt: true,
            audio_closed: false,
            observed_closed: false,
        };
        verifier.pcm.update([1, 2, 3, 4]);
        let correct = verifier.expected_receipt().encode();
        let value = ValueRef {
            slot: 1,
            generation: 1,
            byte_len: correct.len() as u32,
        };
        let mut wrong = correct;
        wrong[52] ^= 1;
        let mut blocked =
            StepIo::<2>::test_frame([None, Some(value)], [false; 2], [Some(1), None], None, 8);
        let inputs = StepInputBytes::test_frame([None, Some(&correct)], None);
        assert_eq!(verifier.step(&mut blocked, &inputs), StepOutcome::Await);
        assert_eq!(verifier.reply, 2);
        let mut ready = StepIo::<2>::test_frame(
            [None, Some(value)],
            [false; 2],
            [Some(value.byte_len), None],
            None,
            8,
        );
        let bad_inputs = StepInputBytes::test_frame([None, Some(&wrong)], None);
        assert_eq!(
            verifier.step(&mut ready, &bad_inputs),
            fail(FailureCode::InvalidInput, 1)
        );
        assert_eq!(verifier.step(&mut ready, &inputs), StepOutcome::Progress);
        assert_eq!(verifier.reply, 3);
    }
}
