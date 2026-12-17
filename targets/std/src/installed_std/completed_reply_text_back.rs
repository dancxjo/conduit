//! Project a completed streamed reply into the same bounded Text as Body Chat.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_ai::{
    view_generated_reply_event, GeneratedReplyEventView, MAXIMUM_GENERATED_REPLIES_PER_PLAY,
    MAXIMUM_GENERATED_REPLY_EVENT_BYTES, MAXIMUM_GENERATED_TEXT_CHUNKS, MAXIMUM_MODEL_TEXT_BYTES,
};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, HostedValueStore, PortId,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::COMPLETED_REPLY_TO_TEXT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct CompletedReplyTextBack {
    reply: u64,
    next_chunk: u64,
    remaining_deltas: u64,
    text: Box<[u8]>,
    length: usize,
    emitted: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for CompletedReplyTextBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        const PORT: PortId = PortId(0);
        if io.input(PORT).is_none() {
            if !io.input_closed(PORT) {
                return StepOutcome::Await;
            }
            if self.next_chunk != 0 {
                return fail(FailureCode::InvalidLifecycle, 1);
            }
            io.consume_closed(PORT).expect("closed reply event Flow");
            return StepOutcome::Complete;
        }
        if self.reply >= MAXIMUM_GENERATED_REPLIES_PER_PLAY {
            return fail(FailureCode::WorkBudgetExhausted, 1);
        }
        let event = bytes
            .input(PORT)
            .and_then(|input| view_generated_reply_event(input).ok());
        match event {
            Some(GeneratedReplyEventView::Delta {
                reply,
                sequence,
                text,
            }) if reply == self.reply && sequence == self.next_chunk => {
                if self.remaining_deltas == 0 {
                    return fail(FailureCode::WorkBudgetExhausted, 2);
                }
                let end = self.length + text.len();
                let Some(destination) = self.text.get_mut(self.length..end) else {
                    return fail(FailureCode::StorageExhausted, 1);
                };
                destination.copy_from_slice(text.as_bytes());
                self.length = end;
                self.next_chunk += 1;
                self.remaining_deltas -= 1;
            }
            Some(GeneratedReplyEventView::Completed { reply })
                if reply == self.reply && self.length != 0 =>
            {
                if !io.output_ready_for(PORT, self.length as u32) {
                    return StepOutcome::Await;
                }
                io.send_prepared(PORT, self.length as u32)
                    .expect("ready completed reply text");
                self.reply += 1;
                self.next_chunk = 0;
                self.emitted = true;
            }
            _ => return fail(FailureCode::InvalidInput, 1),
        }
        io.consume(PORT).expect("present reply event");
        StepOutcome::Progress
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == PortId(0) && self.emitted).then(|| &self.text[..self.length])
    }

    fn step_committed(&mut self) {
        if self.emitted {
            self.clear();
        }
    }

    fn cancel(&mut self) {
        self.clear();
    }
}

impl CompletedReplyTextBack {
    fn clear(&mut self) {
        self.text[..self.length].fill(0);
        self.length = 0;
        self.emitted = false;
    }
}

fn fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = conduit_std_offers::completed_reply_to_text_std_offer();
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
        || !placement.configuration.is_empty()
    {
        return Err(
            "selected completed reply projection differs from its installed contract".into(),
        );
    }
    Ok(BackBudget {
        value_items: 1,
        value_bytes: MAXIMUM_MODEL_TEXT_BYTES,
        maximum_value_bytes: MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32,
        host_requests: 0,
        sign_items: 16,
    })
}

fn prepare(placement: &PlannedGear, _: &mut HostedValueStore) -> Result<InstalledBack, String> {
    budget(placement)?;
    Ok(InstalledBack::CompletedReplyText(CompletedReplyTextBack {
        reply: 0,
        next_chunk: 0,
        remaining_deltas: MAXIMUM_GENERATED_TEXT_CHUNKS,
        text: vec![0; MAXIMUM_MODEL_TEXT_BYTES as usize].into_boxed_slice(),
        length: 0,
        emitted: false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_ai::{GeneratedReplyEvent, GeneratedTextChunk};
    use conduit_kernel::ValueRef;

    #[test]
    fn completion_waits_under_pressure_and_publishes_the_exact_joined_text() {
        let mut back = CompletedReplyTextBack {
            reply: 0,
            next_chunk: 0,
            remaining_deltas: MAXIMUM_GENERATED_TEXT_CHUNKS,
            text: vec![0; MAXIMUM_MODEL_TEXT_BYTES as usize].into_boxed_slice(),
            length: 0,
            emitted: false,
        };
        let input = |bytes: &[u8], output_bytes| {
            StepIo::<1>::test_frame(
                [Some(ValueRef {
                    slot: 0,
                    generation: 1,
                    byte_len: bytes.len() as u32,
                })],
                [false],
                [output_bytes],
                None,
                16,
            )
        };
        for (sequence, text) in ["Pete ", "Oakesworth."].into_iter().enumerate() {
            let event = GeneratedReplyEvent::Delta {
                reply: 0,
                chunk: GeneratedTextChunk::new(sequence as u64, text.into()).unwrap(),
            }
            .encode()
            .unwrap();
            let bytes = StepInputBytes::test_frame([Some(event.as_slice())], None);
            let mut io = input(&event, None);
            assert_eq!(back.step(&mut io, &bytes), StepOutcome::Progress);
            assert!(io.test_consumed(PortId(0)));
            assert!(io.test_prepared_output().is_none());
        }
        let event = GeneratedReplyEvent::Completed { reply: 0 }
            .encode()
            .unwrap();
        let bytes = StepInputBytes::test_frame([Some(event.as_slice())], None);
        let mut blocked = input(&event, Some(1));
        assert_eq!(back.step(&mut blocked, &bytes), StepOutcome::Await);
        assert!(!blocked.test_consumed(PortId(0)));

        let expected = b"Pete Oakesworth.";
        let mut ready = input(&event, Some(expected.len() as u32));
        assert_eq!(back.step(&mut ready, &bytes), StepOutcome::Progress);
        assert!(ready.test_consumed(PortId(0)));
        assert_eq!(
            ready.test_prepared_output(),
            Some((PortId(0), expected.len() as u32))
        );
        assert_eq!(
            StepBack::<1>::prepared_output(&back, PortId(0)),
            Some(expected.as_slice())
        );
    }
}
