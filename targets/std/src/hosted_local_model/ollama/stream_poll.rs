//! Custody of the one incremental Ollama output stream.
use super::{
    configuration_count, LocalModelStreamStep, OllamaLocalModelAdapter, REQUEST_TIMEOUT_SECONDS,
};
use crate::hosted_local_model::ollama_stream::{empty, Session, Step};
use conduit_ai::{GeneratedTextFlowEvidence, GeneratedTextFlowTerminal};
use conduit_core::PlannedGear;

impl OllamaLocalModelAdapter {
    pub(super) fn ensure_stream(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
    ) -> Result<(), GeneratedTextFlowEvidence> {
        let lost = || empty(GeneratedTextFlowTerminal::ProviderLost);
        if placement.kind_id.as_str() != conduit_ai::LLM_STREAM_GENERATE_KIND {
            return Err(lost());
        }
        if self.active_stream.is_some() {
            return Ok(());
        }
        let input = std::str::from_utf8(input).map_err(|_| lost())?;
        let maximum_output_bytes = configuration_count(placement, "maximum-output-bytes")
            .unwrap_or(self.offer.limits.work.maximum_output_bytes())
            .min(self.offer.limits.work.maximum_output_bytes());
        let maximum_tokens = (maximum_output_bytes / 8).clamp(1, 512);
        self.active_stream = Some(Session::spawn(
            &self.endpoint,
            REQUEST_TIMEOUT_SECONDS,
            &self.model_name,
            input,
            maximum_tokens,
            maximum_output_bytes,
        )?);
        Ok(())
    }

    pub(super) fn finish_stream_step(&mut self, step: Step) -> LocalModelStreamStep {
        match step {
            Step::Chunk(chunk) => LocalModelStreamStep::Chunk(chunk),
            Step::Terminal(evidence) => {
                self.active_stream = None;
                LocalModelStreamStep::Terminal(evidence)
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::hosted_local_model::{
        ollama::{
            generation_transport::test_support::{Response, Server},
            work_budget::tests::{finite_adapter_fixture, placement},
        },
        HostedLocalModelAdapter,
    };
    use std::time::{Duration, Instant};

    #[test]
    fn held_provider_leaves_the_stream_call_pending_and_releases_in_order() {
        let server = Server::start([Response::Hold("{\"response\":\"First.\",\"done\":true}\n")]);
        let mut adapter = finite_adapter_fixture();
        adapter.endpoint = server.endpoint.clone();
        let mut selected = placement();
        selected.kind_id = conduit_ai::LLM_STREAM_GENERATE_KIND.into();

        assert_eq!(adapter.begin_stream_step(&selected, b"fixture"), None);
        server.request();
        assert_eq!(adapter.poll_stream_step(), None);

        server.send_late();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut received = Vec::new();
        loop {
            match adapter.poll_stream_step() {
                Some(LocalModelStreamStep::Chunk(chunk)) => received.push(chunk),
                Some(LocalModelStreamStep::Terminal(evidence)) => {
                    assert_eq!(*evidence.terminal(), GeneratedTextFlowTerminal::Completed);
                    break;
                }
                None => std::thread::sleep(Duration::from_millis(1)),
            }
            assert!(Instant::now() < deadline, "stream failed to reach terminal");
        }
        let [chunk] = received.as_slice() else {
            panic!("expected the held chunk exactly once");
        };
        assert_eq!(chunk.text().as_str(), "First.");
        assert_eq!(adapter.poll_stream_step(), None);
        assert!(server.requests.try_recv().is_err());
    }
}
