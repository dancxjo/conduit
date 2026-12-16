//! One selected pool operation owns its stream through terminal delivery.
use super::*;
use crate::hosted_local_model::LocalModelStreamStep;
use conduit_ai::{GeneratedTextFlowEvidence, GeneratedTextFlowRefusal, GeneratedTextFlowTerminal};

impl AdmittedLocalModelPoolMember {
    pub fn is_streaming_generation(&self) -> bool {
        self.placement.kind_id.as_str() == conduit_ai::LLM_STREAM_GENERATE_KIND
    }
}

impl StdHost {
    /// Start once from the exact admitted request, even if the provider
    /// produces no initial chunk. Pending retains the original operation.
    pub fn begin_local_model_pool_stream(
        &mut self,
        member: &mut AdmittedLocalModelPoolMember,
        input: &[u8],
    ) -> Result<Option<LocalModelStreamStep>, String> {
        if !member.is_streaming_generation() || member.operation_started {
            return Err("pool stream requires an unstarted streamed generation placement".into());
        }
        member.operation_started = true;
        member.measurement.start(input);
        if member
            .request_binding
            .as_ref()
            .is_some_and(|binding| !binding.matches(member.measurement.input_identity()))
        {
            member
                .measurement
                .finish(LocalModelAdapterTerminal::Refused, 0);
            return Err("pool stream request differs from its admitted demand".into());
        }
        member.stream_active = true;
        let step = self.local_model.as_mut().map_or_else(
            || Some(provider_lost()),
            |adapter| adapter.begin_stream_step(&member.placement, input),
        );
        Ok(self.settle_pool_stream_step(member, step))
    }

    /// Poll only after admitting an input and when the output Cord has room.
    /// Empty polls cannot select a member, restart work, or release capacity.
    pub fn poll_local_model_pool_stream(
        &mut self,
        member: &mut AdmittedLocalModelPoolMember,
    ) -> Result<Option<LocalModelStreamStep>, String> {
        if !member.stream_active {
            return Err("pool stream is not active".into());
        }
        let step = self.local_model.as_mut().map_or_else(
            || Some(provider_lost()),
            |adapter| adapter.poll_selected_stream_step(&member.placement.placement_id),
        );
        Ok(self.settle_pool_stream_step(member, step))
    }

    pub fn cancel_local_model_pool_stream(&mut self, member: &mut AdmittedLocalModelPoolMember) {
        if core::mem::take(&mut member.stream_active) {
            if let Some(adapter) = self.local_model.as_mut() {
                adapter.cancel_selected_stream(&member.placement.placement_id);
            }
            member.finish_stream_measurement(GeneratedTextFlowTerminal::Cancelled);
        }
    }

    fn settle_pool_stream_step(
        &mut self,
        member: &mut AdmittedLocalModelPoolMember,
        step: Option<LocalModelStreamStep>,
    ) -> Option<LocalModelStreamStep> {
        match step? {
            LocalModelStreamStep::Chunk(chunk) => {
                let flow = member
                    .stream_flow
                    .as_mut()
                    .expect("stream admitted before dispatch");
                if let Err(refusal) = flow.admit(&chunk) {
                    if let Some(adapter) = self.local_model.as_mut() {
                        adapter.cancel_selected_stream(&member.placement.placement_id);
                    }
                    let terminal = match refusal {
                        GeneratedTextFlowRefusal::OutputOverflow
                        | GeneratedTextFlowRefusal::ChunkCountOverflow => {
                            GeneratedTextFlowTerminal::OutputBoundExhausted
                        }
                        _ => GeneratedTextFlowTerminal::NonMonotonic,
                    };
                    return Some(LocalModelStreamStep::Terminal(
                        member.finish_stream_measurement(terminal),
                    ));
                }
                Some(LocalModelStreamStep::Chunk(chunk))
            }
            LocalModelStreamStep::Terminal(evidence) => {
                let terminal = *evidence.terminal();
                Some(LocalModelStreamStep::Terminal(
                    member.finish_stream_measurement(terminal),
                ))
            }
        }
    }
}

impl AdmittedLocalModelPoolMember {
    fn finish_stream_measurement(
        &mut self,
        terminal: GeneratedTextFlowTerminal,
    ) -> GeneratedTextFlowEvidence {
        let evidence = self
            .stream_flow
            .as_mut()
            .expect("stream admitted before dispatch")
            .finish(terminal);
        self.stream_active = false;
        let terminal = match terminal {
            GeneratedTextFlowTerminal::Completed => LocalModelAdapterTerminal::Produced,
            GeneratedTextFlowTerminal::Cancelled => LocalModelAdapterTerminal::Cancelled,
            GeneratedTextFlowTerminal::OutputBoundExhausted => {
                LocalModelAdapterTerminal::ResponseBoundExceeded
            }
            GeneratedTextFlowTerminal::ProviderLost => LocalModelAdapterTerminal::ProviderLost,
            _ => LocalModelAdapterTerminal::Failed,
        };
        self.measurement
            .finish(terminal, *evidence.generated_bytes() as usize);
        evidence
    }
}

fn provider_lost() -> LocalModelStreamStep {
    LocalModelStreamStep::Terminal(
        GeneratedTextFlowEvidence::new(0, 0, GeneratedTextFlowTerminal::ProviderLost, false)
            .expect("empty terminal is bounded"),
    )
}
