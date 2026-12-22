use super::*;
use crate::hosted_local_model::LocalModelStreamStep;
use conduit_ai::{GeneratedTextChunk, GeneratedTextFlowEvidence, GeneratedTextFlowTerminal};

pub(super) const SOURCE: &str = r#"plot fixture (
    >> request: llm/generation-request@1
    result: llm/generated-text-chunk@1...| >>
) {
    model: llm/generate-stream(maximum-input-bytes = 4096, maximum-context-items = 1, maximum-output-bytes = 1024, maximum-work-units = 4096, maximum-history-items = 0)
    request >> model.request
    model.result >> result
}."#;

fn chunk(sequence: u64) -> LocalModelStreamStep {
    LocalModelStreamStep::Chunk(GeneratedTextChunk::new(sequence, "a".into()).unwrap())
}

#[test]
fn pending_and_invalid_chunks_never_become_first_output() {
    for (steps, count, terminal) in [
        (vec![], 0, LocalModelAdapterTerminal::Cancelled),
        (vec![chunk(1)], 0, LocalModelAdapterTerminal::Failed),
        (vec![chunk(0)], 1, LocalModelAdapterTerminal::Cancelled),
        (
            vec![
                chunk(0),
                chunk(1),
                LocalModelStreamStep::Terminal(
                    GeneratedTextFlowEvidence::new(
                        2,
                        2,
                        GeneratedTextFlowTerminal::Completed,
                        false,
                    )
                    .unwrap(),
                ),
            ],
            2,
            LocalModelAdapterTerminal::Produced,
        ),
    ] {
        let NativeFixture {
            mut host,
            plan,
            selection,
            consumer,
            gear,
            ..
        } = native_fixture_with_stream(LocalModelAdapterTerminal::Produced, Some(steps));
        with_demand(&gear, b"request", |demand| {
            let mut member = host
                .prepare_local_model_pool_member_with_demand(&plan, selection, &consumer, demand)
                .unwrap();
            assert!(host
                .begin_local_model_pool_stream(&mut member, b"request")
                .unwrap()
                .is_none());
            assert!(member.prepare_completed_work().is_err());
            for _ in 0..count {
                let Some(LocalModelStreamStep::Chunk(chunk)) =
                    host.poll_local_model_pool_stream(&mut member).unwrap()
                else {
                    panic!("expected a chunk")
                };
                let sequence = *chunk.sequence();
                member.retain_undelivered_chunk(chunk).unwrap();
                assert!(host.poll_local_model_pool_stream(&mut member).is_err());
                member.acknowledge_stream_chunk(sequence).unwrap();
            }
            if terminal == LocalModelAdapterTerminal::Cancelled {
                host.cancel_local_model_pool_stream(&mut member);
            } else {
                assert!(matches!(
                    host.poll_local_model_pool_stream(&mut member).unwrap(),
                    Some(LocalModelStreamStep::Terminal(_))
                ));
            }
            let receipt = member.prepare_completed_work().unwrap().into_owned();
            host.release_local_model_pool_member(member).unwrap();
            let retained = receipt.as_borrowed();
            assert_eq!(retained.terminal(), terminal);
            assert_eq!(retained.output_bytes(), count);
            assert_eq!(retained.first_chunk_latency().is_some(), count != 0);
            if let Some(first) = retained.first_chunk_latency() {
                assert!(first.ticks() <= retained.elapsed().ticks());
            }
        });
    }
}

/// Uses a real local provider and the fixture's sealed member sessions.
/// No remote transport or acoustic timing is inferred from this measurement.
#[cfg(unix)]
#[test]
#[ignore = "requires an explicit local Ollama endpoint and installed model"]
fn selected_local_stream_retains_first_chunk_and_completion_after_release() {
    use crate::hosted_local_model::{LocalModelKindProfile, OllamaDiscovery};
    use std::time::{Duration, Instant};
    let endpoint = std::env::var("CONDUIT_PROOF_OLLAMA").unwrap();
    let name = std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").unwrap();
    let adapter = OllamaDiscovery::discover_at(&endpoint, &name)
        .unwrap()
        .initialize(4096, vec![LocalModelKindProfile::StreamGenerate])
        .unwrap();
    let digest = adapter.offer().identity.model_content_identity.clone();
    let fixture = native_with_adapter(Box::new(adapter), true, Arc::default());
    let input = b"Briefly explain how clouds form in two short sentences.";
    inspection::inspect_dispatch(
        fixture,
        input,
        LocalModelAdapterTerminal::Produced,
        |host, mut member| {
            let deadline = Instant::now() + Duration::from_secs(45);
            let mut next = host
                .begin_local_model_pool_stream(&mut member, input)
                .unwrap();
            let mut chunks = 0;
            let mut bytes = 0;
            loop {
                match next {
                    Some(LocalModelStreamStep::Chunk(chunk)) => {
                        assert_eq!(*chunk.sequence(), chunks);
                        bytes += chunk.text().len();
                        member.retain_undelivered_chunk(chunk).unwrap();
                        member.acknowledge_stream_chunk(chunks).unwrap();
                        chunks += 1;
                    }
                    Some(LocalModelStreamStep::Terminal(_)) => break,
                    None => std::thread::sleep(Duration::from_millis(1)),
                }
                if Instant::now() >= deadline {
                    host.cancel_local_model_pool_stream(&mut member);
                    host.release_local_model_pool_member(member).unwrap();
                    panic!("selected local stream exceeded the proof deadline");
                }
                next = host.poll_local_model_pool_stream(&mut member).unwrap();
            }
            let owned = member.prepare_completed_work().unwrap().into_owned();
            host.release_local_model_pool_member(member).unwrap();
            let receipt = owned.as_borrowed();
            assert_eq!(receipt.terminal(), LocalModelAdapterTerminal::Produced);
            assert_eq!(receipt.output_bytes() as usize, bytes);
            assert!(chunks > 1);
            let first = receipt.first_chunk_latency().unwrap();
            assert!(first.ticks() <= receipt.elapsed().ticks());
            println!("model={digest} first_admitted_chunk_ticks={} completed_ticks={} scale={:?} chunks={chunks} bytes={bytes}",first.ticks(),receipt.elapsed().ticks(),first.scale());
            owned
        },
    );
}
