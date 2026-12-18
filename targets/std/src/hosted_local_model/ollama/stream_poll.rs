//! Custody of the one incremental Ollama output stream.
use super::{
    configuration_count, LocalModelStreamStep, OllamaLocalModelAdapter, REQUEST_TIMEOUT_SECONDS,
};
use crate::hosted_local_model::{
    ollama_stream::{empty, prepare_reply_line, ReplyLine, Session, Step},
    HostedLocalModelAdapter,
};
use conduit_ai::{GeneratedTextFlowEvidence, GeneratedTextFlowTerminal};
use conduit_core::{PlacementId, PlannedGear};
use sha2::{Digest, Sha256};
use std::io::Cursor;

#[derive(Default)]
pub(super) struct PreparedStreamStorage {
    bytes: Box<[u8]>,
    len: usize,
    reply_line: ReplyLine,
}

impl PreparedStreamStorage {
    pub(super) fn prepare(maximum_input_bytes: u64, model_name: &str) -> Self {
        // JSON may escape each input byte to six ASCII bytes. Sixteen bytes
        // cover the context separators, and 256 cover fixed fields and numbers.
        let bytes = 6 * (maximum_input_bytes as usize + model_name.len() + 16) + 256;
        Self {
            bytes: vec![0; bytes].into_boxed_slice(),
            len: 0,
            reply_line: prepare_reply_line(),
        }
    }

    pub(super) fn exchange(&mut self) -> (&[u8], &mut ReplyLine) {
        (&self.bytes[..self.len], &mut self.reply_line)
    }

    fn encode(&mut self, request: &impl serde::Serialize) -> Result<(), serde_json::Error> {
        self.len = 0;
        let mut cursor = Cursor::new(self.bytes.as_mut());
        serde_json::to_writer(&mut cursor, request)?;
        self.len = cursor.position() as usize;
        Ok(())
    }
}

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
        if placement.kind_id.as_str() != conduit_ai::LLM_STREAM_GENERATE_KIND {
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
        let maximum_output_bytes = configuration_count(placement, "maximum-output-bytes")
            .unwrap_or(self.offer.limits.work.maximum_output_bytes())
            .min(self.offer.limits.work.maximum_output_bytes());
        let maximum_tokens = (maximum_output_bytes / 8).clamp(1, 512);
        if input.len() as u64 > self.offer.limits.work.maximum_input_bytes() {
            return Err(lost());
        }
        let mut buffer = std::mem::take(&mut self.prepared_stream_storage);
        let encoded = self
            .generation_request(input, maximum_tokens, true)
            .map_err(|_| lost())
            .and_then(|request| buffer.encode(&request).map_err(|_| lost()));
        self.prepared_stream_storage = buffer;
        encoded?;
        self.prepared_stream_storage.reply_line.clear();
        let session = Session::spawn(
            &self.endpoint,
            REQUEST_TIMEOUT_SECONDS,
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
    fn prepared_request_reuses_exact_storage_for_escaped_json() {
        let adapter = finite_adapter_fixture();
        let mut storage = PreparedStreamStorage::prepare(8, &adapter.model_name);
        let start = storage.bytes.as_ptr();
        for input in ["\0\0\0\0\0\0\0\0", "next"] {
            let request = adapter.generation_request(input, 64, true).unwrap();
            let expected = serde_json::to_vec(&request).unwrap();
            let probe = crate::allocation_probe::begin();
            storage.encode(&request).unwrap();
            assert_eq!(probe.finish_bytes(), 0);
            assert_eq!(storage.exchange().0, expected);
            assert_eq!(storage.bytes.as_ptr(), start);
        }
    }

    #[test]
    fn held_provider_leaves_the_stream_call_pending_and_releases_in_order() {
        let sentences = ["First.", " Second.", " Third."];
        let server = Server::start([Response::Hold(concat!(
            "{\"response\":\"First.\",\"done\":false}\n",
            "{\"response\":\" Second.\",\"done\":false}\n",
            "{\"response\":\" Third.\",\"done\":true}\n",
        ))]);
        let mut adapter = finite_adapter_fixture();
        adapter.endpoint = server.endpoint.clone();
        let mut selected = placement();
        selected.kind_id = conduit_ai::LLM_STREAM_GENERATE_KIND.into();

        adapter.offer.identity.architecture = "gemma3".into();
        let instruction = "Use the observation only.";
        let data = r#"{"observed":"Copper Kite","recalled":[]}"#;
        let input = conduit_ai::encode_generation_context(instruction, data).unwrap();
        adapter.offer.limits.work =
            conduit_ai::LlmWorkBounds::new(input.len() as u64, 1, 1024, 20, 0).unwrap();
        adapter.prepared_stream_storage =
            PreparedStreamStorage::prepare(input.len() as u64, &adapter.model_name);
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
                    assert_eq!(*evidence.chunks(), sentences.len() as u64);
                    assert_eq!(
                        *evidence.generated_bytes(),
                        sentences
                            .iter()
                            .map(|sentence| sentence.len() as u64)
                            .sum::<u64>(),
                    );
                    break;
                }
                None => std::thread::sleep(Duration::from_millis(1)),
            }
            assert!(Instant::now() < deadline, "stream failed to reach terminal");
        }
        assert_eq!(received.len(), sentences.len());
        for (index, (chunk, sentence)) in received.iter().zip(sentences).enumerate() {
            assert_eq!(*chunk.sequence(), index as u64);
            assert_eq!(chunk.text().as_str(), sentence);
        }
        assert_eq!(adapter.poll_stream_step(), None);
        assert!(server.requests.try_recv().is_err());
    }
}
