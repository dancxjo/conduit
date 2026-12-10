//! Repository-only bounded incremental generation through ordinary Plan/Play.
use crate::hosted_local_model::{HostedLocalModelAdapter, OllamaLocalModelAdapter};
use crate::{
    ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter, StdHost,
    StdHostComposition, StdHostConfig, ThreadTimer,
};
use conduit_core::{
    BaseImplementationId, ConnectionTrack, ObservationKind, PortDirection, TerminalDisposition,
};
use conduit_plot::{ProfileCatalog, StartupCatalog};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Instant,
};

const MAXIMUM_TEXT_BYTES: usize = 256;
const REPLY_PROOF_REQUESTS: usize = 2;
const PROMPT: &str = "Reply in one short sentence: hello from Conduit.";
const REPLY_PROMPT: &str =
    "Repeat exactly these three sentences, with no other text: Rain falls. Clouds drift. Creeks rise.";

#[derive(Debug, Serialize)]
pub struct StreamProofReceipt {
    pub proof_class: &'static str,
    pub host_id: String,
    pub boot_id: String,
    pub model_content_identity: String,
    pub implementation_id: String,
    pub plan_id: String,
    pub play_id: String,
    pub terminal_sign_id: String,
    pub chunk_count: u64,
    pub generated_text: String,
    pub text_sha256: String,
    pub first_delivery_us: u64,
    pub last_delivery_us: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_reply_completion_us: Option<u64>,
    pub elapsed_us: u64,
    pub timing_scope: &'static str,
    pub value_capacity_before: (usize, usize),
    pub value_capacity_after: (usize, usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Chunks,
    Sentences,
    Replies,
}

struct Receiver {
    delivered: Arc<AtomicU64>,
    text: Box<[u8]>,
    length: usize,
    started: Instant,
    first: Option<u64>,
    last: u64,
    mode: Output,
    reply: u64,
    segment: u32,
    first_reply_completion: Option<u64>,
}
impl ExternalForeOutputAdapter for Receiver {
    fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
        if output.front_port_id.as_str() != "chunks" || output.track != ConnectionTrack::Payload {
            return Err("stream proof received an unexpected external Fore".into());
        }
        let expected = self.delivered.load(Ordering::Relaxed);
        let (sequence, text) = match output.value_kind.as_str() {
            conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND if self.mode == Output::Replies => {
                use conduit_tongues::CommittedReplySpeech;
                let event = CommittedReplySpeech::decode(&output.bytes)
                    .map_err(|error| format!("stream proof reply event: {error:?}"))?;
                let text = match event {
                    CommittedReplySpeech::Segment { reply, segment }
                        if reply == self.reply && segment.sequence == self.segment =>
                    {
                        self.segment += 1;
                        segment.text
                    }
                    CommittedReplySpeech::Completed { reply } if reply == self.reply => {
                        if self.segment == 0 {
                            return Err(
                                "stream proof reply completed without a spoken segment".into()
                            );
                        }
                        self.first_reply_completion
                            .get_or_insert_with(|| self.started.elapsed().as_micros() as u64);
                        self.reply += 1;
                        self.segment = 0;
                        String::new()
                    }
                    _ => return Err("stream proof reply boundary is out of order".into()),
                };
                (expected, text)
            }
            conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND if self.mode == Output::Sentences => {
                let segment = conduit_tongues::decode_speakable_segment(&output.bytes)
                    .map_err(|error| format!("stream proof sentence: {error:?}"))?;
                (u64::from(segment.sequence), segment.text)
            }
            conduit_ai::GENERATED_TEXT_CHUNK_VALUE_KIND if self.mode == Output::Chunks => {
                let (sequence, text) = conduit_ai::view_generated_text_chunk(&output.bytes)
                    .map_err(|error| format!("stream proof chunk: {error:?}"))?;
                (sequence, text.to_owned())
            }
            _ => return Err("stream proof received an unexpected value Kind".into()),
        };
        if output.sequence != expected || sequence != expected {
            return Err("stream proof output sequence is not contiguous".into());
        }
        let text = text.as_bytes();
        let end = self
            .length
            .checked_add(text.len())
            .ok_or("stream proof text overflow")?;
        if end > self.text.len() {
            return Err("stream proof exceeds admitted text bound".into());
        }
        self.text[self.length..end].copy_from_slice(text);
        self.length = end;
        let now = self.started.elapsed().as_micros() as u64;
        self.first.get_or_insert(now);
        self.last = now;
        self.delivered.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

pub fn run(adapter: OllamaLocalModelAdapter) -> Result<StreamProofReceipt, String> {
    run_with_adapter(
        Box::new(adapter),
        Arc::new(AtomicU64::new(0)),
        "ollama-stream-kernel-plan-play",
    )
}

/// Observe live reply commits through the installed streaming Back and the
/// ordinary speech committer, without allocating a physical speech provider.
pub fn run_replies(adapter: OllamaLocalModelAdapter) -> Result<StreamProofReceipt, String> {
    run_with_selected_output(
        Box::new(adapter),
        Arc::new(AtomicU64::new(0)),
        "ollama-reply-events-kernel-plan-play",
        Output::Replies,
    )
}

fn run_with_adapter(
    adapter: Box<dyn HostedLocalModelAdapter>,
    delivered: Arc<AtomicU64>,
    proof_class: &'static str,
) -> Result<StreamProofReceipt, String> {
    run_with_selected_output(adapter, delivered, proof_class, Output::Chunks)
}

fn run_with_selected_output(
    adapter: Box<dyn HostedLocalModelAdapter>,
    delivered: Arc<AtomicU64>,
    proof_class: &'static str,
    mode: Output,
) -> Result<StreamProofReceipt, String> {
    let model_content_identity = adapter.offer().identity.model_content_identity.clone();
    let fresh = StdHost::new();
    let ad = fresh.advertisement();
    let extra = if mode == Output::Replies {
        vec![
            adapter
                .offer()
                .streaming_reply_offer()
                .map_err(|error| format!("streaming reply offer: {error:?}"))?
                .ok_or("stream proof needs a selected reply back")?,
            conduit_std_offers::generated_streaming_replies_commit_offer(),
        ]
    } else if mode == Output::Sentences {
        vec![conduit_std_offers::generated_speech_commit_offer()]
    } else {
        Vec::new()
    };
    let mut host = StdHost::new_with_local_model_capabilities(
        StdHostConfig {
            host_id: ad.host_id.clone(),
            boot_id: ad.boot_id.clone(),
            offer_generation: ad.offer_generation,
        },
        StdHostComposition::reference(),
        adapter,
        extra,
    )?;
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profiles)
        .map_err(|e| e.to_string())?;
    startup
        .insert_value_kind_alias(
            "ProofRequest",
            conduit_core::kind_id(conduit_ai::GENERATION_REQUEST_VALUE_KIND),
        )
        .map_err(|e| e.to_string())?;
    let (output_kind, projection) = if mode == Output::Sentences {
        conduit_ai::install_model_text_catalog(&mut startup, &mut profiles)
            .map_err(|error| error.to_string())?;
        conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profiles)?;
        (
            conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND,
            "project: llm/generated-chunk-to-text
 commit: speech/commit-generated-text
 model.result >> project.chunk
 project.text >> commit.generated
 commit.segments >> chunks",
        )
    } else if mode == Output::Replies {
        conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profiles)?;
        (
            conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND,
            "commit: speech/commit-streaming-replies
 model.result >> commit.generated
 commit.segments >> chunks",
        )
    } else {
        (
            conduit_ai::GENERATED_TEXT_CHUNK_VALUE_KIND,
            "model.result >> chunks",
        )
    };
    startup
        .insert_value_kind_alias("ProofChunk", conduit_core::kind_id(output_kind))
        .map_err(|error| error.to_string())?;
    let (model_kind, input_flow) = if mode == Output::Replies {
        (conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND, "...|")
    } else {
        (conduit_ai::LLM_STREAM_GENERATE_KIND, "")
    };
    let output_bound = if mode == Output::Replies {
        format!(
            " <= {}B",
            conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES
        )
    } else {
        String::new()
    };
    let source = format!("plot stream-proof (
 >> request: ProofRequest{input_flow}
 chunks: ProofChunk...|{output_bound} >>
) {{
 model: {model_kind}(maximum-input-bytes = 4096, maximum-context-items = 1, maximum-output-bytes = {MAXIMUM_TEXT_BYTES}, maximum-work-units = 4096, maximum-history-items = 0)
 request >> model.request
 {projection}
}}.
");
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&source),
        &startup,
    )
    .map_err(|e| format!("stream proof check: {} {}", e.code, e.message))?;
    let authored =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "stream-proof", &profiles)
            .map_err(|e| format!("stream proof expansion: {} {}", e.code, e.message))?;
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&authored.expanded, &hosts)
        .map_err(|e| e.to_string())?;
    let capacity = if mode == Output::Replies {
        conduit_ai::MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32
    } else {
        conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNK_VALUE_BYTES as u32
    };
    let boundaries = [
        (PortDirection::Input, "request"),
        (PortDirection::Output, "chunks"),
    ]
    .into_iter()
    .map(|(direction, name)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: capacity,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authored,
        &hosts,
        &choices,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: capacity,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .map_err(|e| e.to_string())?;
    if !conduit_core::verify_plan(&plan) {
        return Err("stream proof Plan verification refused".into());
    }
    let [fragment] = plan.fragments.as_slice() else {
        return Err("stream proof requires one exact local fragment".into());
    };
    let placement = fragment
        .placements
        .iter()
        .find(|p| p.kind_id.as_str() == model_kind)
        .ok_or("stream proof has no exact streaming placement")?;
    let implementation_id = placement.implementation_id.as_str().to_owned();
    let request_count = if mode == Output::Replies {
        REPLY_PROOF_REQUESTS
    } else {
        1
    };
    let mut receiver = Receiver {
        delivered,
        text: vec![0; request_count * MAXIMUM_TEXT_BYTES].into_boxed_slice(),
        length: 0,
        started: Instant::now(),
        first: None,
        last: 0,
        mode,
        reply: 0,
        segment: 0,
        first_reply_completion: None,
    };
    let input = || ExternalForeInput {
        front_port_id: "request".into(),
        track: ConnectionTrack::Payload,
        bytes: match mode {
            Output::Replies => REPLY_PROMPT,
            _ => PROMPT,
        }
        .as_bytes()
        .to_vec(),
    };
    let report = if mode == Output::Replies {
        let inputs: [_; REPLY_PROOF_REQUESTS] = std::array::from_fn(|_| input());
        let report = host.run_external_plot_sequence_to(
            fragment.clone(),
            &inputs,
            &mut receiver,
            &mut Vec::new(),
            &mut ThreadTimer,
        )?;
        if receiver.reply != REPLY_PROOF_REQUESTS as u64 {
            return Err("stream proof did not deliver both reply completion markers".into());
        }
        report
    } else {
        host.run_external_plot_to(
            fragment.clone(),
            &[input()],
            &mut receiver,
            &mut Vec::new(),
            &mut ThreadTimer,
        )?
    };
    let elapsed_us = receiver.started.elapsed().as_micros() as u64;
    let terminal = report
        .observations
        .iter()
        .find(|event| {
            matches!(
                event.kind,
                ObservationKind::PlanTerminal {
                    disposition: TerminalDisposition::Completed
                }
            )
        })
        .ok_or("stream proof did not complete")?;
    let kernel = report
        .kernel
        .ok_or("stream proof did not use the execution kernel")?;
    if kernel.active_play.plan_id != plan.plan_id
        || kernel.value_allocation_capacity_before != kernel.value_allocation_capacity_after
    {
        return Err("stream proof identity or admitted value capacity changed".into());
    }
    let text =
        String::from_utf8(receiver.text[..receiver.length].to_vec()).map_err(|e| e.to_string())?;
    Ok(StreamProofReceipt {
        proof_class,
        host_id: hosts[0].host_id.as_str().into(),
        boot_id: hosts[0].boot_id.as_str().into(),
        model_content_identity,
        implementation_id,
        plan_id: plan.plan_id.as_str().into(),
        play_id: kernel.active_play.active_play_id.as_str().into(),
        terminal_sign_id: terminal.sign_id.as_str().into(),
        chunk_count: receiver.delivered.load(Ordering::Relaxed),
        text_sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
        generated_text: text,
        first_delivery_us: receiver.first.ok_or("stream proof produced no chunks")?,
        last_delivery_us: receiver.last,
        first_reply_completion_us: receiver.first_reply_completion,
        elapsed_us,
        timing_scope:
            "Plan/Play including preparation; excludes provider discovery and initialization",
        value_capacity_before: kernel.value_allocation_capacity_before,
        value_capacity_after: kernel.value_allocation_capacity_after,
    })
}

#[cfg(test)]
#[path = "local_model_stream_proof_tests.rs"]
mod tests;
