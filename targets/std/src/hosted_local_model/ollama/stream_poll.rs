//! Custody of the one incremental Ollama output stream.
use super::{
    work_budget::FiniteWorkBudget, LocalModelStreamStep, OllamaLocalModelAdapter,
    REQUEST_TIMEOUT_SECONDS,
};
use crate::hosted_local_model::{
    ollama_stream::{empty, Session, Step},
    HostedLocalModelAdapter,
};
use conduit_ai::{GeneratedTextFlowEvidence, GeneratedTextFlowTerminal};
use conduit_core::{PlacementId, PlannedGear};
use sha2::{Digest, Sha256};

pub(super) struct ActiveStream {
    placement: PlacementId,
    input_sha256: [u8; 32],
    pub(super) session: Session,
}

impl ActiveStream {
    pub(super) fn belongs_to(&self, placement: &PlacementId) -> bool {
        &self.placement == placement
    }
}

impl OllamaLocalModelAdapter {
    pub(super) fn stream_request(
        &self,
        input: &str,
        maximum_tokens: u64,
    ) -> Result<Vec<u8>, GeneratedTextFlowEvidence> {
        let lost = || empty(GeneratedTextFlowTerminal::ProviderLost);
        let request = self
            .generation_request(input, maximum_tokens, true)
            .map_err(|_| lost())?;
        serde_json::to_vec(&request).map_err(|_| lost())
    }

    pub(super) fn ensure_stream(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
    ) -> Result<(), GeneratedTextFlowEvidence> {
        let lost = || empty(GeneratedTextFlowTerminal::ProviderLost);
        if !conduit_ai::is_streaming_generation_kind(placement.kind_id.as_str()) {
            return Err(lost());
        }
        let input_sha256 = Sha256::digest(input).into();
        if let Some(active) = &self.active_stream {
            return if active.belongs_to(&placement.placement_id)
                && active.input_sha256 == input_sha256
            {
                Ok(())
            } else {
                Err(lost())
            };
        }
        let input = std::str::from_utf8(input).map_err(|_| lost())?;
        let budget = FiniteWorkBudget::admit(placement, self.offer.limits.work, input.len())
            .map_err(|_| lost())?;
        let maximum_output_bytes = budget.output_bytes();
        // The stream independently enforces its UTF-8 byte limit. A fixed
        // bytes-per-token estimate can stop a short valid reply prematurely.
        let maximum_tokens = budget.decoder_tokens(maximum_output_bytes.min(512));
        let body = self.stream_request(input, maximum_tokens)?;
        let session = Session::spawn(
            &self.endpoint,
            REQUEST_TIMEOUT_SECONDS,
            body,
            maximum_output_bytes,
        )?;
        self.active_stream = Some(ActiveStream {
            placement: placement.placement_id.clone(),
            input_sha256,
            session,
        });
        Ok(())
    }

    pub(super) fn poll_owned_stream(
        &mut self,
        placement: &PlacementId,
    ) -> Option<LocalModelStreamStep> {
        if self
            .active_stream
            .as_ref()
            .is_some_and(|active| active.belongs_to(placement))
        {
            self.poll_stream_step()
        } else {
            Some(LocalModelStreamStep::Terminal(empty(
                GeneratedTextFlowTerminal::ProviderLost,
            )))
        }
    }

    pub(super) fn cancel_owned_stream(&mut self, placement: &PlacementId) {
        if self
            .active_stream
            .as_ref()
            .is_some_and(|active| active.belongs_to(placement))
        {
            self.cancel_stream();
        }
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
        adapter.offer.limits.work = conduit_ai::LlmWorkBounds::new(4096, 1, 256, 64, 0).unwrap();
        let mut selected = placement();
        selected.kind_id = conduit_ai::LLM_STREAM_GENERATE_KIND.into();

        adapter.offer.identity.architecture = "gemma3".into();
        let instruction = "Use the observation only.";
        let data = r#"{"observed":"Copper Kite","recalled":[]}"#;
        let input = conduit_ai::encode_generation_context(instruction, data).unwrap();
        assert_eq!(adapter.begin_stream_step(&selected, &input), None);
        let wire_request = server.request();
        let (_, payload) = wire_request.split_once("\r\n\r\n").unwrap();
        let request: serde_json::Value = serde_json::from_str(payload).unwrap();
        assert_eq!(
            request["prompt"],
            format!("{instruction}\n\nEvidence:\n{data}")
        );
        assert!(request.get("system").is_none());
        assert_eq!(request["stream"], true);
        assert_eq!(request["think"], false);
        assert_eq!(request["options"]["num_predict"], 64);
        assert_eq!(adapter.poll_stream_step(), None);

        let Some(LocalModelStreamStep::Terminal(refused)) =
            adapter.begin_stream_step(&selected, b"changed request")
        else {
            panic!("changed input must not attach to the active stream");
        };
        assert_eq!(*refused.terminal(), GeneratedTextFlowTerminal::ProviderLost);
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
