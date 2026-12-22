//! Project framed UTF-8 deltas to one Text on each normal generation boundary.
//! Published text is model output. It makes no claim about acoustic delivery.
use super::super::{
    back::{BackBudget, BackFactory, InstalledBack},
    episode_loop_back::{exact_pure_gear, fail},
};
use conduit_ai::{
    borrow_generated_turn_event, GeneratedTurnView, MAXIMUM_GENERATED_TURN_TEXT_BYTES as LIMIT,
};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    FailureCode, HostedValueStore, PortId,
};

pub(in crate::installed_std) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::COMPLETED_TURN_TEXT_IMPLEMENTATION,
    budget,
    prepare,
};

fn budget(gear: &PlannedGear) -> Result<BackBudget, String> {
    exact_pure_gear(gear, &conduit_std_offers::completed_turn_text_offer())?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: LIMIT as u32,
        maximum_value_bytes: LIMIT as u32,
        host_requests: 0,
        sign_items: 32,
    })
}

fn prepare(gear: &PlannedGear, _: &mut HostedValueStore) -> Result<InstalledBack, String> {
    budget(gear)?;
    Ok(InstalledBack::CompletedTurnText(Collector::new()))
}

#[derive(Clone, Copy)]
struct Cursor {
    turn: u16,
    sequence: u64,
    used: usize,
}

pub(in crate::installed_std) struct Collector {
    bytes: Box<[u8]>,
    current: Cursor,
    staged: Option<Cursor>,
}

impl Collector {
    fn new() -> Self {
        Self {
            bytes: vec![0; LIMIT].into_boxed_slice(),
            current: Cursor {
                turn: 0,
                sequence: 0,
                used: 0,
            },
            staged: None,
        }
    }
}

const EVENTS: PortId = PortId(0);
const TEXT: PortId = PortId(0);

impl<const PORTS: usize> StepBack<PORTS> for Collector {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        self.staged = None;
        let cur = self.current;
        if cur.turn == 0 {
            if !io.output_ready_for(TEXT, 0) {
                return StepOutcome::Await;
            }
            if io.send_prepared(TEXT, 0).is_err() {
                return fail(FailureCode::WorkBudgetExhausted, 1);
            }
            self.staged = Some(Cursor { turn: 1, ..cur });
            return StepOutcome::Progress;
        }
        let Some(input) = bytes.input(EVENTS) else {
            if !io.input_closed(EVENTS) {
                return StepOutcome::Await;
            }
            if cur.used != 0 || io.consume_closed(EVENTS).is_err() {
                return fail(FailureCode::InvalidInput, 1);
            }
            return StepOutcome::Complete;
        };
        let next = match borrow_generated_turn_event(input) {
            Ok(GeneratedTurnView::Chunk {
                turn,
                sequence,
                text,
            }) if turn == cur.turn && sequence == cur.sequence => {
                let used = cur.used + text.len();
                let Some(tail) = self.bytes.get_mut(cur.used..used) else {
                    return fail(FailureCode::StorageExhausted, 1);
                };
                // Speculation writes only the uncommitted suffix.
                tail.copy_from_slice(text.as_bytes());
                Cursor {
                    turn,
                    sequence: sequence + 1,
                    used,
                }
            }
            Ok(GeneratedTurnView::Completed { turn }) if turn == cur.turn => {
                if cur.used != 0 {
                    if !io.output_ready_for(TEXT, cur.used as u32) {
                        return StepOutcome::Await;
                    }
                    if io.send_prepared(TEXT, cur.used as u32).is_err() {
                        return fail(FailureCode::WorkBudgetExhausted, 1);
                    }
                }
                Cursor {
                    turn: turn + 1,
                    sequence: 0,
                    used: 0,
                }
            }
            _ => return fail(FailureCode::InvalidInput, 2),
        };
        if io.consume(EVENTS).is_err() {
            return fail(FailureCode::InvalidLifecycle, 1);
        }
        self.staged = Some(next);
        StepOutcome::Progress
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == TEXT
            && (self.current.turn == 0 || self.current.used != 0)
            && self.staged?.turn != self.current.turn)
            .then_some(&self.bytes[..self.current.used])
    }

    fn step_committed(&mut self) {
        if let Some(next) = self.staged.take() {
            self.current = next;
        }
    }

    fn cancel(&mut self) {
        self.staged = None;
        self.bytes.fill(0);
        self.current.used = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_ai::{encode_generated_text_chunk, GeneratedTextChunk};
    use conduit_kernel::ValueRef;

    fn chunk(turn: u16, sequence: u64, text: &str) -> Vec<u8> {
        let delta = GeneratedTextChunk::new(sequence, text.into()).unwrap();
        let mut wire = turn.to_le_bytes().to_vec();
        wire.extend(encode_generated_text_chunk(&delta).unwrap());
        wire
    }

    fn step(c: &mut Collector, input: Option<&[u8]>, credit: u32) -> StepOutcome {
        let value = input.map(|v| ValueRef {
            slot: 0,
            generation: 1,
            byte_len: v.len() as u32,
        });
        let mut io = StepIo::test_frame([value], [input.is_none()], [Some(credit)], None, 8);
        let result = c.step(&mut io, &StepInputBytes::test_frame([input], None));
        assert_eq!(io.test_consumed(EVENTS), result == StepOutcome::Progress);
        result
    }

    fn commit(c: &mut Collector) {
        <Collector as StepBack<1>>::step_committed(c);
    }
    fn output(c: &Collector) -> Option<&[u8]> {
        <Collector as StepBack<1>>::prepared_output(c, TEXT)
    }

    fn initialized() -> Collector {
        let mut c = Collector::new();
        let mut io = StepIo::test_frame([None], [false], [Some(4096)], None, 8);
        assert_eq!(
            c.step(&mut io, &StepInputBytes::test_frame([None], None)),
            StepOutcome::Progress
        );
        assert_eq!(output(&c), Some([].as_slice()));
        commit(&mut c);
        c
    }

    #[test]
    fn projects_only_completed_text_once_under_pressure_without_allocating() {
        let mut c = initialized();
        let a = chunk(1, 0, "One. ");
        let b = chunk(1, 1, "🍂");
        let next = chunk(2, 0, "Next");
        let alloc = crate::allocation_probe::begin();
        for delta in [&a, &b] {
            assert_eq!(step(&mut c, Some(delta), 0), StepOutcome::Progress);
            assert!(output(&c).is_none());
            commit(&mut c);
        }
        assert_eq!(step(&mut c, Some(&[1, 0]), 8), StepOutcome::Await);
        assert!(output(&c).is_none());
        assert_eq!(step(&mut c, Some(&[1, 0]), 9), StepOutcome::Progress);
        assert_eq!(output(&c), Some("One. 🍂".as_bytes()));
        commit(&mut c);
        assert!(output(&c).is_none());
        assert_eq!(step(&mut c, Some(&next), 0), StepOutcome::Progress);
        commit(&mut c);
        assert_eq!(step(&mut c, Some(&[2, 0]), 4), StepOutcome::Progress);
        assert_eq!(output(&c), Some("Next".as_bytes()));
        commit(&mut c);
        assert_eq!(step(&mut c, None, 0), StepOutcome::Complete);
        assert_eq!(alloc.finish(), 0);
    }

    #[test]
    fn no_partial_publication_on_invalid_order_overflow_close_or_cancellation() {
        let mut c = initialized();
        let first = chunk(1, 0, &"x".repeat(LIMIT));
        assert_eq!(step(&mut c, Some(&first), 0), StepOutcome::Progress);
        commit(&mut c);
        for input in [
            Some(first.as_slice()),
            Some(&[2, 0]),
            Some(chunk(1, 1, "!").as_slice()),
            None,
        ] {
            assert!(matches!(step(&mut c, input, 4096), StepOutcome::Fail(_)));
            assert!(output(&c).is_none());
        }
        assert_eq!(step(&mut c, Some(&[1, 0]), 4096), StepOutcome::Progress);
        assert_eq!(output(&c).unwrap().len(), LIMIT);
        <Collector as StepBack<1>>::cancel(&mut c);
        assert!(output(&c).is_none());
        assert!(c.bytes.iter().all(|b| *b == 0));
    }
}
