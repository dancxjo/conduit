use super::*;
use crate::hosted_local_model::{LocalModelAdapterTerminal, LocalModelStreamStep};
use conduit_ai::*;
use std::collections::VecDeque;

struct FakeIncremental {
    offer: LocalModelOffer,
    chunks: VecDeque<GeneratedTextChunk>,
    count: u64,
    bytes: u64,
    delivered: Arc<AtomicU64>,
    lost: bool,
    cancelled: bool,
}
impl HostedLocalModelAdapter for FakeIncremental {
    fn offer(&self) -> &LocalModelOffer {
        &self.offer
    }
    fn current_pool_health(&self) -> conduit_core::PoolRealizationHealth {
        conduit_core::PoolRealizationHealth::Ready
    }
    fn execute(
        &mut self,
        _: &conduit_core::PlannedGear,
        _: &[u8],
        _: &mut Vec<u8>,
    ) -> LocalModelAdapterTerminal {
        panic!("streaming proof must use incremental Host Calls")
    }
    fn execute_stream_step(
        &mut self,
        placement: &conduit_core::PlannedGear,
        input: &[u8],
    ) -> LocalModelStreamStep {
        let expected_prompt = if placement.kind_id.as_str() == LLM_GENERATE_REPLY_EVENTS_KIND {
            REPLY_PROMPT
        } else {
            PROMPT
        };
        assert_eq!(input, expected_prompt.as_bytes());
        if let Some(chunk) = self.chunks.pop_front() {
            return LocalModelStreamStep::Chunk(chunk);
        }
        if !self.lost && !self.cancelled && self.count > 1 {
            assert!(
                self.delivered.load(Ordering::Relaxed) > 0,
                "delivery must begin before provider terminal"
            );
        }
        LocalModelStreamStep::Terminal(
            GeneratedTextFlowEvidence::new(
                self.count,
                self.bytes,
                if self.cancelled {
                    GeneratedTextFlowTerminal::Cancelled
                } else if self.lost {
                    GeneratedTextFlowTerminal::ProviderLost
                } else {
                    GeneratedTextFlowTerminal::Completed
                },
                false,
            )
            .unwrap(),
        )
    }
}
fn provider(chunks: &[(u64, String)], delivered: Arc<AtomicU64>) -> FakeIncremental {
    FakeIncremental {
        offer: LocalModelOffer {
            identity: LocalModelIdentity {
                runtime_name: "named-fake-incremental".into(),
                runtime_version: "1".into(),
                runtime_build_identity: "fixture/build1".into(),
                model_name: "fixture-model".into(),
                model_content_identity: "fixture/content1".into(),
                architecture: "fixture".into(),
                parameter_profile: "tiny".into(),
                quantization: "exact".into(),
            },
            limits: LocalModelLimits {
                work: LlmWorkBounds::new(4096, 1, 4096, 4096, 0).unwrap(),
                model_bytes: 1,
                admitted_memory_mib: 1,
                compute: LocalModelComputeNeed {
                    minimum_lanes: 1,
                    preferred_lanes: 2,
                    maximum_lanes: 4,
                    minimum_service_guarantee: conduit_core::ComputeServiceGuarantee::Shared,
                },
                maximum_in_flight: 1,
                maximum_queue_items: 4,
                maximum_queue_bytes: 16384,
                cancellation_supported: true,
                cache_policy: LocalModelCachePolicy::OneLoadedModelUntilShutdown,
            },
            supported_profiles: vec![LocalModelKindProfile::StreamGenerate],
            initialized: true,
            lifecycle: LocalModelLifecycleState::Ready,
            determinism: LlmDeterminismProfile::ProviderNondeterministic,
        },
        chunks: chunks
            .iter()
            .map(|(sequence, text)| GeneratedTextChunk::new(*sequence, text.clone()).unwrap())
            .collect(),
        count: chunks.len() as u64,
        bytes: chunks.iter().map(|(_, text)| text.len() as u64).sum(),
        delivered,
        lost: false,
        cancelled: false,
    }
}
#[test]
fn incremental_chunks_cross_flow_fore_before_provider_terminal() {
    let count = Arc::new(AtomicU64::new(0));
    let chunks: Vec<_> = (0..12).map(|sequence| (sequence, "x".into())).collect();
    let fake = provider(&chunks, count.clone());
    let receipt = run_with_adapter(Box::new(fake), count, "named-fake-incremental").unwrap();
    assert_eq!(receipt.generated_text, "x".repeat(chunks.len()));
    assert_eq!(receipt.chunk_count, chunks.len() as u64);
    assert!(receipt.value_capacity_before.0 < conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNKS as usize);
    assert_eq!(receipt.value_capacity_before, receipt.value_capacity_after);
    assert!(receipt.first_delivery_us <= receipt.last_delivery_us);
    assert!(!receipt.terminal_sign_id.is_empty());
}
#[test]
fn committed_sentence_crosses_flow_fore_before_provider_terminal() {
    let count = Arc::new(AtomicU64::new(0));
    let text = "The creek is quiet. The trail is clear.";
    let fake = provider(
        &[
            (0, "The creek is quiet. ".into()),
            (1, "The".into()),
            (2, " trail".into()),
            (3, " is".into()),
            (4, " clear.".into()),
        ],
        count.clone(),
    );
    let receipt = run_with_selected_output(
        Box::new(fake),
        count,
        "fenced-sentence-flow",
        Output::Sentences,
    )
    .unwrap();
    assert_eq!(receipt.generated_text, text);
    assert_eq!(receipt.chunk_count, 2);
    assert_eq!(receipt.value_capacity_before, receipt.value_capacity_after);
}

#[test]
fn ordered_sentence_flow_completes_two_provider_replies_in_one_play() {
    struct TwoReplies {
        provider: FakeIncremental,
        reply: u64,
        chunk: u64,
        pending: Option<LocalModelStreamStep>,
        pending_polls: u8,
        delivered_before_reply: u64,
    }
    impl HostedLocalModelAdapter for TwoReplies {
        fn offer(&self) -> &LocalModelOffer {
            self.provider.offer()
        }
        fn current_pool_health(&self) -> conduit_core::PoolRealizationHealth {
            self.provider.current_pool_health()
        }
        fn execute(
            &mut self,
            placement: &conduit_core::PlannedGear,
            input: &[u8],
            output: &mut Vec<u8>,
        ) -> LocalModelAdapterTerminal {
            self.provider.execute(placement, input, output)
        }
        fn begin_stream_step(
            &mut self,
            placement: &conduit_core::PlannedGear,
            input: &[u8],
        ) -> Option<LocalModelStreamStep> {
            assert!(
                self.pending.is_none(),
                "a second call replaced a pending chunk"
            );
            self.pending = Some(self.execute_stream_step(placement, input));
            self.pending_polls = 0;
            None
        }

        fn poll_stream_step(&mut self) -> Option<LocalModelStreamStep> {
            if self.pending_polls == 0 {
                self.pending_polls = 1;
                return None;
            }
            self.pending.take()
        }

        fn execute_stream_step(
            &mut self,
            placement: &conduit_core::PlannedGear,
            input: &[u8],
        ) -> LocalModelStreamStep {
            assert_eq!(
                placement.kind_id.as_str(),
                conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND
            );
            assert_eq!(input, REPLY_PROMPT.as_bytes());
            assert!(self.reply < 2);
            if self.chunk == 0 {
                self.delivered_before_reply = self.provider.delivered.load(Ordering::Relaxed);
            }
            let parts = REPLY_PARTS;
            let Some(text) = parts.get(self.chunk as usize) else {
                assert!(
                    self.provider.delivered.load(Ordering::Relaxed) > self.delivered_before_reply,
                    "the reply must emit committed speech before provider completion"
                );
                self.reply += 1;
                self.chunk = 0;
                return LocalModelStreamStep::Terminal(
                    GeneratedTextFlowEvidence::new(
                        parts.len() as u64,
                        parts.iter().map(|delta| delta.len() as u64).sum(),
                        GeneratedTextFlowTerminal::Completed,
                        false,
                    )
                    .unwrap(),
                );
            };
            let chunk = GeneratedTextChunk::new(self.chunk, (*text).into()).unwrap();
            self.chunk += 1;
            LocalModelStreamStep::Chunk(chunk)
        }
    }

    const REPLY_PARTS: [&str; 4] = [
        "The creek is quiet. ",
        "The trail",
        " runs beside the creek and crosses three old footbridges. ",
        "The path then climbs gradually toward a shelter at the edge of the woods",
    ];
    let expected_text = REPLY_PARTS.concat().repeat(REPLY_PROOF_REQUESTS);
    assert!(expected_text.len() > MAXIMUM_TEXT_BYTES);
    let count = Arc::new(AtomicU64::new(0));
    let fake = TwoReplies {
        provider: provider(&[], count.clone()),
        reply: 0,
        chunk: 0,
        pending: None,
        pending_polls: 0,
        delivered_before_reply: 0,
    };
    let receipt =
        run_with_selected_output(Box::new(fake), count, "fenced-reply-flow", Output::Replies)
            .unwrap();
    let completion = receipt.first_reply_completion_us.unwrap();
    assert!(receipt.first_delivery_us <= completion);
    assert!(completion <= receipt.last_delivery_us);
    assert_eq!(receipt.generated_text, expected_text);
    assert!(receipt.value_capacity_before.0 < conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNKS as usize);
    assert_eq!(receipt.value_capacity_before, receipt.value_capacity_after);
}

#[test]
fn reordered_and_overflowing_chunks_do_not_produce_success_receipts() {
    for chunks in [
        vec![(1, "wrong first sequence".into())],
        vec![(0, "x".repeat(MAXIMUM_TEXT_BYTES + 1))],
    ] {
        let count = Arc::new(AtomicU64::new(0));
        let fake = provider(&chunks, count.clone());
        assert!(run_with_adapter(Box::new(fake), count, "named-fake-incremental").is_err());
    }
}
#[test]
fn provider_loss_and_absent_stream_offer_are_refused() {
    for lost in [false, true] {
        let count = Arc::new(AtomicU64::new(0));
        let mut fake = provider(&[], count.clone());
        if lost {
            fake.lost = true;
        } else {
            fake.offer.supported_profiles = vec![LocalModelKindProfile::Generate];
        }
        assert!(run_with_adapter(Box::new(fake), count, "named-fake-incremental").is_err());
    }
}

#[test]
fn loss_after_chunks_preserves_incremental_delivery_and_refuses_success() {
    let count = Arc::new(AtomicU64::new(0));
    let mut fake = provider(
        &[(0, "Partial ".into()), (1, "reply".into())],
        count.clone(),
    );
    fake.lost = true;
    let error =
        run_with_adapter(Box::new(fake), count.clone(), "named-fake-incremental").unwrap_err();
    assert!(error.contains("54"), "{error}");
    assert!(count.load(Ordering::Relaxed) > 0);
}
#[test]
fn ordered_provider_loss_preserves_committed_speech_without_completing_reply() {
    let count = Arc::new(AtomicU64::new(0));
    let mut fake = provider(
        &[(0, "The creek is quiet. ".into()), (1, "The trail".into())],
        count.clone(),
    );
    fake.lost = true;
    let error = run_with_selected_output(
        Box::new(fake),
        count.clone(),
        "fenced-reply-loss",
        Output::Replies,
    )
    .unwrap_err();
    assert!(error.contains("54"), "{error}");
    assert_eq!(count.load(Ordering::Relaxed), 1);
}

#[test]
fn cancelled_provider_stream_is_distinct_from_loss_or_completed_flow() {
    let count = Arc::new(AtomicU64::new(0));
    let mut fake = provider(&[], count.clone());
    fake.cancelled = true;
    let error = run_with_adapter(Box::new(fake), count, "named-fake-incremental").unwrap_err();
    assert!(error.contains("Cancelled"), "{error}");
}
