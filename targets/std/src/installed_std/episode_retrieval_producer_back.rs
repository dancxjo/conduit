//! One captured reflection request. Only the kernel admits and schedules it.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_chat::{
    PreparedEpisodeRetrievalProducer, MAXIMUM_EPISODE_RETRIEVAL_CAPTURE_BYTES as MAX,
};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId,
};
const EXPERIENCE: PortId = PortId(0);
const MEMORY: PortId = PortId(1);
const CONTEXT: PortId = PortId(2);
const INTENT: PortId = PortId(3);
const POLICY: PortId = PortId(4);
const CLOCK: PortId = PortId(5);
const WINDOW: PortId = PortId(0);
const CAPTURE: PortId = PortId(1);
const INTENT_CURRENT: PortId = PortId(2);
pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::EPISODE_RETRIEVAL_PRODUCER_IMPLEMENTATION,
    budget,
    prepare,
};
pub(super) static HISTORY_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::EPISODE_HISTORY_RETRIEVAL_PRODUCER_IMPLEMENTATION,
    budget,
    prepare,
};

fn uses_history(gear: &PlannedGear) -> bool {
    gear.kind_id.as_str() == conduit_chat::EPISODE_HISTORY_RETRIEVAL_PRODUCER_KIND
}

pub(super) struct EpisodeRetrievalProducerBack {
    producer: Box<PreparedEpisodeRetrievalProducer>,
    staged: bool,
    current: [Vec<u8>; 3],
    candidate: Vec<u8>,
    candidate_slot: Option<usize>,
    context_closed: bool,
    experience_closed: bool,
    complete: bool,
}
fn failure(detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure {
        code: FailureCode::InvalidInput,
        detail,
    })
}
impl<const PORTS: usize> StepBack<PORTS> for EpisodeRetrievalProducerBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.complete {
            return StepOutcome::Complete;
        }
        if let Some(context) = bytes.input(CONTEXT) {
            if self.producer.admit_context(context).is_err() {
                return failure(1);
            }
            return if io.consume(CONTEXT).is_ok() {
                StepOutcome::Progress
            } else {
                failure(2)
            };
        }
        if io.input_closed(CONTEXT) && !self.context_closed {
            self.context_closed = true;
            return if io.consume_closed(CONTEXT).is_ok() {
                StepOutcome::Progress
            } else {
                failure(2)
            };
        }
        // Current ports carry replacements, not a fresh packet for every
        // episode. A committed replacement wins a tie with a sampled experience.
        for (index, port) in [INTENT, POLICY, CLOCK].into_iter().enumerate() {
            if let Some(value) = bytes.input(port) {
                if value.len() > 4096 {
                    return failure(5);
                }
                self.candidate.clear();
                self.candidate.extend_from_slice(value);
                self.candidate_slot = Some(index);
                return if io.consume(port).is_ok() {
                    StepOutcome::Progress
                } else {
                    failure(2)
                };
            }
        }
        if let Some(experience) = bytes.input(EXPERIENCE) {
            if !self.producer.has_context() {
                return if self.context_closed {
                    failure(1)
                } else {
                    StepOutcome::Await
                };
            }
            let Some(memory) = bytes.input(MEMORY) else {
                return if io.input_closed(MEMORY) {
                    failure(3)
                } else {
                    StepOutcome::Await
                };
            };
            if self.current.iter().any(Vec::is_empty) {
                return StepOutcome::Await;
            }
            if !io.output_ready(WINDOW)
                || !io.output_ready(CAPTURE)
                || !io.output_ready(INTENT_CURRENT)
            {
                return StepOutcome::Await;
            }
            if self
                .producer
                .stage(
                    experience,
                    memory,
                    &self.current[0],
                    &self.current[1],
                    &self.current[2],
                )
                .is_err()
            {
                return failure(4);
            }
            let (window, capture) = (
                self.producer.window().len() as u32,
                self.producer.capture().len() as u32,
            );
            if !io.output_ready_for(WINDOW, window)
                || !io.output_ready_for(CAPTURE, capture)
                || !io.output_ready_for(INTENT_CURRENT, self.current[0].len() as u32)
            {
                self.producer.cancel();
                return StepOutcome::Await;
            }
            for input in [EXPERIENCE, MEMORY] {
                if io.consume(input).is_err() {
                    return failure(2);
                }
            }
            if io.send_prepared(WINDOW, window).is_err()
                || io.send_prepared(CAPTURE, capture).is_err()
                || io
                    .send_prepared(INTENT_CURRENT, self.current[0].len() as u32)
                    .is_err()
            {
                return failure(2);
            }
            self.staged = true;
            return StepOutcome::Progress;
        }
        if io.input_closed(EXPERIENCE) && !self.experience_closed {
            self.experience_closed = true;
            return if io.consume_closed(EXPERIENCE).is_ok() {
                StepOutcome::Progress
            } else {
                failure(2)
            };
        }
        if !self.experience_closed {
            return StepOutcome::Await;
        }
        let Some(memory) = bytes.input(MEMORY) else {
            return if io.input_closed(MEMORY) {
                failure(3)
            } else {
                StepOutcome::Await
            };
        };
        if self.producer.check_memory(memory).is_err() {
            return failure(4);
        }
        if io.consume(MEMORY).is_err() {
            return failure(2);
        }
        // Retire the authored Current inputs only after all begun episodes have
        // completed. No new work is admitted during closure.
        for input in [INTENT, POLICY, CLOCK] {
            if bytes.input(input).is_some() && io.consume(input).is_err() {
                return failure(2);
            }
        }
        self.complete = true;
        StepOutcome::Complete
    }
    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        if !self.staged {
            return None;
        }
        match port {
            WINDOW => Some(self.producer.window()),
            CAPTURE => Some(self.producer.capture()),
            INTENT_CURRENT => Some(&self.current[0]),
            _ => None,
        }
    }
    fn step_committed(&mut self) {
        if let Some(index) = self.candidate_slot.take() {
            core::mem::swap(&mut self.current[index], &mut self.candidate);
        }
        if core::mem::take(&mut self.staged) {
            self.producer.commit();
        }
    }
    fn cancel(&mut self) {
        self.producer.cancel();
        self.candidate_slot = None;
        self.candidate.clear();
        self.staged = false;
        self.complete = true;
    }
}
fn budget(gear: &PlannedGear) -> Result<BackBudget, String> {
    let mut identity = gear.clone();
    identity.configuration.clear();
    super::episode_loop_back::exact_pure_gear(
        &identity,
        &if uses_history(gear) {
            conduit_std_offers::episode_history_retrieval_producer_offer()
        } else {
            conduit_std_offers::episode_retrieval_producer_offer()
        },
    )?;
    configuration(gear)?;
    Ok(BackBudget {
        value_items: 3,
        value_bytes: (MAX + conduit_ai::TEMPORAL_EVIDENCE_FLOW_MAX_BYTES + 4096) as u32,
        maximum_value_bytes: MAX as u32,
        host_requests: 0,
        sign_items: 16,
    })
}
fn prepare(
    gear: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    budget(gear)?;
    Ok(InstalledBack::EpisodeRetrievalProducer(
        EpisodeRetrievalProducerBack {
            producer: Box::new(if uses_history(gear) {
                PreparedEpisodeRetrievalProducer::prepare_history()
            } else {
                PreparedEpisodeRetrievalProducer::prepare()
            }),
            staged: false,
            current: configuration(gear)?,
            candidate: Vec::with_capacity(4096),
            candidate_slot: None,
            context_closed: false,
            experience_closed: false,
            complete: false,
        },
    ))
}

#[cfg(test)]
mod tests;

fn configuration(gear: &PlannedGear) -> Result<[Vec<u8>; 3], String> {
    use conduit_core::ConfigurationValue;
    use conduit_plot::rust_binding::NativeRustBinding;
    if gear.configuration.len() != 3 {
        return Err("retrieval producer requires intent, policy, clock".into());
    }
    let mut current = core::array::from_fn(|_| Vec::with_capacity(4096));
    for (index, key) in ["intent", "policy", "clock"].into_iter().enumerate() {
        let entry = gear
            .configuration
            .iter()
            .find(|c| c.key == key)
            .ok_or("retrieval control missing")?;
        let ConfigurationValue::Structured(value) = &entry.value else {
            return Err("retrieval control must be native".into());
        };
        let bytes = value.canonical_value();
        if bytes.len() > 4096 {
            return Err("retrieval control exceeds prepared bound".into());
        }
        match index {
            0 => {
                conduit_ai::TemporalRetrievalIntent::decode(bytes)
                    .map_err(|_| "invalid retrieval intent")?;
            }
            1 => {
                conduit_ai::ContextSelectionPolicy::decode(bytes)
                    .map_err(|_| "invalid context policy")?;
            }
            _ => {
                conduit_chat::EpisodeRetrievalClockClass::decode(bytes)
                    .map_err(|_| "invalid clock class")?;
            }
        }
        current[index].extend_from_slice(bytes);
    }
    Ok(current)
}
