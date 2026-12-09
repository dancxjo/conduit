//! Initialize and publish one bounded reply stream.
use super::*;

impl OllamaLocalModelAdapter {
    pub(super) fn prepare_stream_step(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
        nonblocking: bool,
    ) -> Result<(), conduit_ai::GeneratedTextFlowEvidence> {
        use super::super::ollama_stream::{empty, Session};
        use conduit_ai::GeneratedTextFlowTerminal::ProviderLost;
        if !matches!(
            placement.kind_id.as_str(),
            conduit_ai::LLM_STREAM_GENERATE_KIND | conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND
        ) {
            return Err(empty(ProviderLost));
        }
        if self.active_stream.is_some() {
            return Ok(());
        }
        let maximum_output_bytes = configuration_count(placement, "maximum-output-bytes")
            .unwrap_or(self.offer.limits.work.maximum_output_bytes())
            .min(self.offer.limits.work.maximum_output_bytes());
        let maximum_tokens = (maximum_output_bytes / 8).clamp(1, 512);
        let body = request::stream_body(
            &self.model_name,
            input,
            maximum_tokens,
            &self.offer.identity.architecture,
        )
        .map_err(|_| empty(ProviderLost))?;
        let session = Session::spawn(
            &self.endpoint,
            REQUEST_TIMEOUT_SECONDS,
            &body,
            maximum_output_bytes,
        )?;
        if nonblocking {
            #[cfg(unix)]
            session
                .make_nonblocking()
                .map_err(|_| empty(ProviderLost))?;
            #[cfg(not(unix))]
            return Err(empty(ProviderLost));
        }
        self.active_stream = Some(session);
        Ok(())
    }

    pub(super) fn publish_stream_step(
        &mut self,
        step: super::super::ollama_stream::Step,
    ) -> LocalModelStreamStep {
        match step {
            super::super::ollama_stream::Step::Chunk(chunk) => LocalModelStreamStep::Chunk(chunk),
            super::super::ollama_stream::Step::Terminal(evidence) => {
                self.active_stream = None;
                LocalModelStreamStep::Terminal(evidence)
            }
        }
    }
}
