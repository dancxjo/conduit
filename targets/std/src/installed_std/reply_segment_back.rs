//! Project a committed reply segment to the exact ordinary Chat Face input.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, HostedValueStore, PortId,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::REPLY_SEGMENT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct ReplySegmentBack {
    output: Box<[u8]>,
    length: usize,
    reply: u64,
    reply_open: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for ReplySegmentBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let port = PortId(0);
        if io.input(port).is_some() {
            let event = bytes
                .input(port)
                .and_then(|input| conduit_tongues::committed_reply_parts(input).ok());
            let Some((reply, segment)) = event.filter(|(reply, _)| *reply == self.reply) else {
                return StepOutcome::Fail(Failure {
                    code: FailureCode::InvalidInput,
                    detail: 0,
                });
            };
            if let Some(segment) = segment {
                if !io.output_ready_for(port, segment.len() as u32) {
                    return StepOutcome::Await;
                }
                self.output[..segment.len()].copy_from_slice(segment);
                self.length = segment.len();
                io.send_prepared(port, self.length as u32)
                    .expect("ready reply segment output");
                self.reply_open = true;
            } else {
                let Some(next) = self.reply.checked_add(1) else {
                    return StepOutcome::Fail(Failure {
                        code: FailureCode::InvalidInput,
                        detail: 1,
                    });
                };
                self.reply = next;
                self.reply_open = false;
            }
            io.consume(port).expect("present committed reply event");
            return StepOutcome::Progress;
        }
        if io.input_closed(port) {
            if self.reply_open {
                return StepOutcome::Fail(Failure {
                    code: FailureCode::InvalidInput,
                    detail: 2,
                });
            }
            io.consume_closed(port)
                .expect("committed reply Flow closed");
            return StepOutcome::Complete;
        }
        StepOutcome::Await
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == PortId(0) && self.length != 0).then(|| &self.output[..self.length])
    }

    fn step_committed(&mut self) {
        self.output[..self.length].fill(0);
        self.length = 0;
    }

    fn cancel(&mut self) {
        <Self as StepBack<PORTS>>::step_committed(self);
    }
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = conduit_std_offers::reply_segment_std_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.semantic_contract != offer.semantic_contract
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.limits != offer.limits
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
        || !placement.configuration.is_empty()
    {
        return Err("selected reply segment projection differs from installation".into());
    }
    Ok(BackBudget {
        value_items: 1,
        value_bytes: conduit_tongues::MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES as u32,
        maximum_value_bytes: conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
        host_requests: 0,
        sign_items: 16,
    })
}

fn prepare(placement: &PlannedGear, _: &mut HostedValueStore) -> Result<InstalledBack, String> {
    budget(placement)?;
    Ok(InstalledBack::ReplySegment(ReplySegmentBack {
        output: vec![0; conduit_tongues::MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES]
            .into_boxed_slice(),
        length: 0,
        reply: 0,
        reply_open: false,
    }))
}
