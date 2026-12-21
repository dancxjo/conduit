//! Observe the two synthetic requests at the installed adapter boundary.
//! Compare the second history against raw first-turn deltas after Play.
use super::{HostedLocalModelAdapter, StdHost};
use crate::hosted_local_model::{LocalModelAdapterTerminal, LocalModelStreamStep};
use conduit_core::{PlacementId, PlannedGear};
use std::sync::{Arc, Mutex};

struct Capture {
    first: Vec<u8>,
    answer: Vec<u8>,
    second: Vec<u8>,
}

pub(super) struct Evidence(Arc<Mutex<Capture>>);
struct Observer {
    inner: Box<dyn HostedLocalModelAdapter>,
    capture: Arc<Mutex<Capture>>,
}

pub(super) fn observe(host: &mut StdHost) -> Evidence {
    let buffer = || Vec::with_capacity(conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES);
    let capture = Arc::new(Mutex::new(Capture {
        first: buffer(),
        answer: buffer(),
        second: buffer(),
    }));
    let inner = host.local_model.take().unwrap();
    host.local_model = Some(Box::new(Observer {
        inner,
        capture: capture.clone(),
    }));
    Evidence(capture)
}

impl Evidence {
    pub(super) fn verify(self, expects_answer: bool) {
        let capture = self.0.lock().unwrap();
        let first: serde_json::Value = serde_json::from_slice(&capture.first).unwrap();
        let second: serde_json::Value = serde_json::from_slice(&capture.second).unwrap();
        assert_eq!(first["history"], serde_json::json!([]));
        assert_ne!(
            first["source_turn_identity"],
            second["source_turn_identity"]
        );
        assert!(!capture.answer.is_empty());
        let mut expected = vec![serde_json::json!({
            "role": conduit_chat::BodyChatRole::Human, "text": first["current_message"]
        })];
        if expects_answer {
            expected.push(serde_json::json!({
                "role": conduit_chat::BodyChatRole::Body,
                "text": std::str::from_utf8(&capture.answer).unwrap(),
            }));
        }
        assert_eq!(second["history"].as_array().unwrap(), &expected);
    }
}

impl Observer {
    fn record(&self, step: Option<LocalModelStreamStep>) -> Option<LocalModelStreamStep> {
        if let Some(LocalModelStreamStep::Chunk(delta)) = &step {
            let mut capture = self.capture.try_lock().unwrap();
            if capture.second.is_empty() {
                assert!(capture.answer.len() + delta.text().len() <= capture.answer.capacity());
                capture.answer.extend_from_slice(delta.text().as_bytes());
            }
        }
        step
    }
}

impl HostedLocalModelAdapter for Observer {
    fn offer(&self) -> &conduit_ai::LocalModelOffer {
        self.inner.offer()
    }
    fn prepare_background_generation(&mut self, gears: &[PlannedGear]) -> Result<(), String> {
        self.inner.prepare_background_generation(gears)
    }
    fn execute(&mut self, _: &PlannedGear, _: &[u8], _: &mut Vec<u8>) -> LocalModelAdapterTerminal {
        panic!("expected streaming generation")
    }
    fn begin_stream_step(
        &mut self,
        gear: &PlannedGear,
        input: &[u8],
    ) -> Option<LocalModelStreamStep> {
        {
            let mut c = self.capture.try_lock().unwrap();
            let slot = if c.first.is_empty() || c.first == input {
                &mut c.first
            } else {
                &mut c.second
            };
            if slot.is_empty() {
                assert!(!input.is_empty() && input.len() <= slot.capacity());
                slot.extend_from_slice(input);
            } else {
                assert_eq!(slot.as_slice(), input);
            }
        }
        let step = self.inner.begin_stream_step(gear, input);
        self.record(step)
    }
    fn poll_stream_step(&mut self) -> Option<LocalModelStreamStep> {
        let step = self.inner.poll_stream_step();
        self.record(step)
    }
    fn poll_selected_stream_step(
        &mut self,
        placement: &PlacementId,
    ) -> Option<LocalModelStreamStep> {
        let step = self.inner.poll_selected_stream_step(placement);
        self.record(step)
    }
    fn cancel_stream(&mut self) {
        self.inner.cancel_stream()
    }
    fn cancel_selected_stream(&mut self, placement: &PlacementId) {
        self.inner.cancel_selected_stream(placement)
    }
}
