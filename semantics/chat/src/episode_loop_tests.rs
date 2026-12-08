use alloc::{string::ToString, vec, vec::Vec};

use conduit_ai::{
    llm_contract, LlmDeterminismProfile, ModelDerivedResult, ModelFailure, ModelResultDisposition,
    ModelResultProvenance, ModelWorkAccounting, LLM_GENERATE_FLOW_KIND,
};
use conduit_body::{Body, BodyConversationContext, BodyConversationContextBasis};
use conduit_core::{CheckedPlotId, KindSemanticLaw, PortTemporal, SignId, SourceDocumentId};
use conduit_plot::rust_binding::NativeRustBinding;

use crate::*;

fn context(wake_sequence: u64, name: &str) -> Vec<u8> {
    let body = Body::born(
        SourceDocumentId::from("source/episode"),
        CheckedPlotId::from("checked/episode"),
        1,
        SignId::from("sign/episode/born"),
    )
    .unwrap();
    let (_, wake) = body
        .wake(wake_sequence, SignId::from("sign/episode/wake"))
        .unwrap();
    encode_body_conversation_context(&BodyConversationContext {
        schema: "conduit.body/conversation-context-value@2".into(),
        display_name: name.into(),
        body_id: wake.body_id.clone(),
        wake_id: wake.wake_id.clone(),
        wake_sequence,
        basis: BodyConversationContextBasis {
            body_id: wake.body_id,
            wake_id: wake.wake_id,
            wake_sequence,
            revision: 1,
        },
        hosts: vec![],
        active_plots: vec![],
        current_plan_id: None,
        active_play_id: None,
        lines: vec![],
        recent_sign_ids: vec![],
    })
    .unwrap()
}

fn observation(identity: &str, content: &str, retain: bool) -> Vec<u8> {
    EpisodeObservation::new(content.into(), identity.into(), retain)
        .unwrap()
        .encode()
        .unwrap()
}

fn result(text: &str, disposition: ModelResultDisposition) -> Vec<u8> {
    let contract = llm_contract(LLM_GENERATE_FLOW_KIND).unwrap();
    let payload = text.as_bytes().to_vec();
    serde_json::to_vec(&ModelDerivedResult {
        provenance: ModelResultProvenance::ModelDerived,
        payload_kind: contract.result_payload_kind.as_str().to_string(),
        accounting: ModelWorkAccounting {
            input_bytes: 64,
            context_items: 1,
            output_bytes: payload.len() as u64,
            work_units: 1,
            history_items: 0,
        },
        payload,
        implementation_identity: "fixture/episode-model".into(),
        request_identity: "episode-request/fixture".into(),
        run_identity: "run/fixture".into(),
        confidence: None,
        disposition,
        determinism: LlmDeterminismProfile::DeterministicValidationFixture,
    })
    .unwrap()
}

/// Runs one episode through composer, retainer, and memory cell.
fn episode(
    composer: &mut EpisodeComposer,
    memory: &mut EpisodeMemoryCell,
    seen: &str,
    retain: bool,
    answer: &str,
) -> (serde_json::Value, EpisodeRecord) {
    composer
        .compose(&observation(seen, seen, retain), memory.current())
        .unwrap();
    let prompt: serde_json::Value = serde_json::from_slice(composer.request()).unwrap();
    let pending = composer.pending().to_vec();
    composer.commit();
    let mut retainer = EpisodeRetainer::new();
    let record = retainer
        .retain(&pending, &result(answer, ModelResultDisposition::Produced))
        .unwrap()
        .to_vec();
    memory.apply(&record).unwrap();
    memory.commit();
    (prompt, EpisodeRecord::decode(&record).unwrap())
}

#[test]
fn second_episode_recalls_only_the_selected_first_episode() {
    let mut composer = EpisodeComposer::new();
    let mut memory = EpisodeMemoryCell::new().unwrap();
    composer.admit_context(&context(2, "Pete")).unwrap();

    let (first_prompt, first) = episode(&mut composer, &mut memory, "door", true, "hello");
    assert_eq!(first_prompt["recalled"].as_array().unwrap().len(), 0);
    assert_eq!(*first.episode(), 1);
    assert!(first.recalled().get().is_empty());

    let (second_prompt, second) = episode(&mut composer, &mut memory, "lamp", false, "again");
    let recalled = second_prompt["recalled"].as_array().unwrap();
    assert_eq!(recalled.len(), 1);
    assert_eq!(recalled[0]["observation"]["origin"], "observation");
    assert_eq!(recalled[0]["observation"]["content"], "door");
    assert_eq!(recalled[0]["response"]["origin"], "model_derived");
    assert_eq!(recalled[0]["response"]["content"], "hello");
    assert_ne!(
        first_prompt["request_identity"],
        second_prompt["request_identity"]
    );
    assert_eq!(second.recalled().get().len(), 1);
    assert_eq!(second.body_id(), first.body_id());
    assert_eq!(second.wake_id(), first.wake_id());
    assert!(!*second.retained());

    // The unselected second episode advanced memory but was not retained.
    let state = EpisodeMemoryState::decode(memory.current()).unwrap();
    assert_eq!(*state.completed(), 2);
    assert_eq!(state.memories().get().len(), 1);
}

#[test]
fn memory_is_a_bounded_ring_and_rejects_out_of_order_records() {
    let mut composer = EpisodeComposer::new();
    let mut memory = EpisodeMemoryCell::new().unwrap();
    composer.admit_context(&context(1, "Pete")).unwrap();
    let mut pending = Vec::new();
    for index in 0..6 {
        let seen = alloc::format!("seen-{index}");
        composer
            .compose(&observation(&seen, &seen, true), memory.current())
            .unwrap();
        pending = composer.pending().to_vec();
        composer.commit();
        let record = EpisodeRetainer::new()
            .retain(&pending, &result("ok", ModelResultDisposition::Produced))
            .unwrap()
            .to_vec();
        memory.apply(&record).unwrap();
        memory.commit();
    }
    let state = EpisodeMemoryState::decode(memory.current()).unwrap();
    let kept: Vec<u64> = state
        .memories()
        .get()
        .iter()
        .map(|m| *m.episode())
        .collect();
    assert_eq!(kept, vec![3, 4, 5, 6]);

    let stale = EpisodeRetainer::new()
        .retain(&pending, &result("ok", ModelResultDisposition::Produced))
        .unwrap()
        .to_vec();
    assert_eq!(memory.apply(&stale), Err(EpisodeRefusal::MemoryOutOfOrder));
    // A memory Current that lags the begun episodes cannot start another one.
    let lagging = initial_episode_memory();
    assert_eq!(
        composer.compose(&observation("x", "x", true), &lagging),
        Err(EpisodeRefusal::MemoryOutOfOrder)
    );
}

#[test]
fn context_and_inputs_are_refused_truthfully() {
    let mut composer = EpisodeComposer::new();
    let memory = EpisodeMemoryCell::new().unwrap();
    assert_eq!(
        composer.compose(&observation("a", "a", true), memory.current()),
        Err(EpisodeRefusal::ContextMissing)
    );
    assert_eq!(
        composer.admit_context(b"{}"),
        Err(EpisodeRefusal::ContextMalformed)
    );
    composer.admit_context(&context(1, "Pete")).unwrap();
    composer.admit_context(&context(1, "Renamed")).unwrap();
    assert_eq!(
        composer.admit_context(&context(2, "Pete")),
        Err(EpisodeRefusal::ContextChangedIdentity)
    );
    assert_eq!(
        composer.compose(b"not a value", memory.current()),
        Err(EpisodeRefusal::ObservationMalformed)
    );
    assert_eq!(composer.begun(), 0);

    composer
        .compose(&observation("a", "a", true), memory.current())
        .unwrap();
    composer.cancel();
    composer.commit();
    assert_eq!(composer.begun(), 0);
    composer
        .compose(&observation("a", "a", true), memory.current())
        .unwrap();
    let pending = composer.pending().to_vec();
    let mut retainer = EpisodeRetainer::new();
    assert_eq!(
        retainer.retain(
            &pending,
            &result(
                "",
                ModelResultDisposition::Failed(ModelFailure::ImplementationFailure)
            )
        ),
        Err(EpisodeRefusal::ResponseNotProduced)
    );
    assert_eq!(
        retainer.retain(b"{}", &result("x", ModelResultDisposition::Produced)),
        Err(EpisodeRefusal::PendingMalformed)
    );
    let mut padded = result("x", ModelResultDisposition::Produced);
    padded.push(b' ');
    assert_eq!(
        retainer.retain(&pending, &padded),
        Err(EpisodeRefusal::ResponseMalformed)
    );
}

#[test]
fn prompt_drops_oldest_recall_to_stay_within_its_bound() {
    let mut composer = EpisodeComposer::new();
    let mut memory = EpisodeMemoryCell::new().unwrap();
    composer.admit_context(&context(1, "Pete")).unwrap();
    let wide = "w".repeat(250);
    let answer = "a".repeat(500);
    for _ in 0..4 {
        composer
            .compose(&observation("wide", &wide, true), memory.current())
            .unwrap();
        let pending = composer.pending().to_vec();
        composer.commit();
        let record = EpisodeRetainer::new()
            .retain(&pending, &result(&answer, ModelResultDisposition::Produced))
            .unwrap()
            .to_vec();
        memory.apply(&record).unwrap();
        memory.commit();
    }
    composer
        .compose(&observation("wide", &wide, true), memory.current())
        .unwrap();
    assert!(composer.request().len() <= MAXIMUM_EPISODE_PROMPT_BYTES);
    let pending = EpisodePending::decode(composer.pending()).unwrap();
    let recalled: Vec<u64> = pending
        .recalled()
        .get()
        .iter()
        .map(|m| *m.episode())
        .collect();
    assert!(recalled.len() < 4);
    assert_eq!(recalled.last(), Some(&4));
}

#[test]
fn kind_contracts_declare_the_memory_cell_as_the_only_initialized_delay() {
    let compose = episode_compose_semantic_contract();
    let retain = episode_retain_semantic_contract();
    let memory = episode_memory_semantic_contract();
    assert!(compose.semantic_laws.is_empty());
    assert!(retain.semantic_laws.is_empty());
    assert_eq!(
        retain.outputs[0].temporal,
        PortTemporal::Flow { closes: false }
    );
    let law = memory
        .semantic_laws
        .iter()
        .find_map(|law| match law {
            KindSemanticLaw::InitializedState(law) => Some(law),
            _ => None,
        })
        .unwrap();
    assert_eq!(law.update_port_id.as_str(), "update");
    assert_eq!(law.current_port_id.as_str(), "current");
    assert_eq!(law.initial, initial_episode_memory());
    let empty = EpisodeMemoryState::decode(&law.initial).unwrap();
    assert_eq!(*empty.completed(), 0);
    assert!(empty.memories().get().is_empty());
}

#[test]
fn retained_response_accepts_512_utf8_bytes_and_refuses_513_without_truncating() {
    let mut composer = EpisodeComposer::new();
    composer.admit_context(&context(2, "Pete")).unwrap();
    let memory = EpisodeMemoryCell::new().unwrap();
    composer
        .compose(
            &observation("obs/boundary", "A light.", true),
            memory.current(),
        )
        .unwrap();
    let pending = composer.pending().to_vec();
    let mut retainer = EpisodeRetainer::new();
    let fits = "é".repeat(256);
    let record = retainer
        .retain(&pending, &result(&fits, ModelResultDisposition::Produced))
        .unwrap();
    assert_eq!(
        EpisodeRecord::decode(record)
            .unwrap()
            .response()
            .unwrap()
            .content(),
        &fits
    );
    let too_long = alloc::format!("{fits}x");
    assert_eq!(
        retainer.retain(
            &pending,
            &result(&too_long, ModelResultDisposition::Produced)
        ),
        Err(EpisodeRefusal::ResponseBoundExceeded)
    );
}

#[test]
fn experience_recall_ranks_observed_terms_and_excludes_model_only_matches() {
    let mut composer = EpisodeComposer::new();
    let mut memory = EpisodeMemoryCell::new().unwrap();
    composer.admit_context(&context(2, "Pete")).unwrap();
    episode(
        &mut composer,
        &mut memory,
        "hallway switch label",
        true,
        "first",
    );
    episode(&mut composer, &mut memory, "switch relay", true, "second");
    episode(
        &mut composer,
        &mut memory,
        "garden temperature",
        true,
        "hallway switch label",
    );

    let trigger = EpisodeObservation::new(
        "What hallway switch label LABEL?".into(),
        "query/1".into(),
        false,
    )
    .unwrap();
    composer
        .compose_episode(trigger, memory.current(), Some(b"{}"))
        .unwrap();
    let selected = composer.recollection().unwrap();
    let wire = episode_recollection_request(&selected).unwrap();
    assert!(wire.len() <= MAXIMUM_EPISODE_PROMPT_BYTES);
    let context = conduit_ai::decode_generation_context(core::str::from_utf8(&wire).unwrap())
        .unwrap()
        .unwrap();
    let mut original: serde_json::Value = serde_json::from_slice(composer.request()).unwrap();
    let instruction = original
        .as_object_mut()
        .unwrap()
        .remove("instruction")
        .unwrap();
    assert_eq!(instruction.as_str().unwrap(), context.instruction());
    assert_eq!(
        original,
        serde_json::from_str::<serde_json::Value>(context.data()).unwrap()
    );
    let selected = crate::EpisodeRecollection::decode(&selected).unwrap();
    let malformed = crate::EpisodeRecollection::new(
        selected.display_name().clone(),
        selected.pending().clone(),
        crate::EpisodeRecallScores::new(conduit_plot::rust_binding::BoundedSequence::new())
            .unwrap(),
    )
    .unwrap()
    .encode()
    .unwrap();
    assert_eq!(
        episode_recollection_request(&malformed),
        Err(EpisodeRefusal::PendingMalformed)
    );

    let request: serde_json::Value = serde_json::from_slice(composer.request()).unwrap();
    let recalled = request["recalled"].as_array().unwrap();
    assert_eq!(recalled.len(), 2);
    assert_eq!(recalled[0]["episode"], 2);
    assert_eq!(recalled[0]["shared_observation_terms"], 1);
    assert_eq!(recalled[1]["episode"], 1);
    assert_eq!(recalled[1]["shared_observation_terms"], 3);
    let pending = EpisodePending::decode(composer.pending()).unwrap();
    assert_eq!(
        pending
            .recalled()
            .get()
            .iter()
            .map(|item| *item.episode())
            .collect::<Vec<_>>(),
        vec![2, 1]
    );
}

#[test]
fn episode_checkpoint_keeps_its_wake_and_byte_bound() {
    let mut original = EpisodeComposer::new();
    original.admit_context(&context(2, "Pete")).unwrap();
    let mut memory = EpisodeMemoryCell::from_checkpoint(&initial_episode_memory()).unwrap();
    let answer = "x".repeat(512);
    for index in 1..=6 {
        let seen = alloc::format!("checkpoint episode {index}");
        episode(&mut original, &mut memory, &seen, true, &answer);
        assert!(memory.current().len() <= MAXIMUM_EPISODE_CHECKPOINT_BYTES);
    }
    let restored = EpisodeMemoryCell::from_checkpoint(memory.current()).unwrap();
    let state = EpisodeMemoryState::decode(restored.current()).unwrap();
    assert_eq!(*state.completed(), 6);
    assert_eq!(*state.memories().get().iter().last().unwrap().episode(), 6);

    let input = observation("follow-up", "checkpoint episode", false);
    let mut replacement = EpisodeComposer::new();
    replacement.admit_context(&context(3, "Pete")).unwrap();
    assert_eq!(
        replacement.compose(&input, restored.current()),
        Err(EpisodeRefusal::ContextChangedIdentity)
    );
    let mut replacement = EpisodeComposer::new();
    replacement.admit_context(&context(2, "Pete")).unwrap();
    replacement.compose(&input, restored.current()).unwrap();
    assert_eq!(
        *EpisodePending::decode(replacement.pending())
            .unwrap()
            .episode(),
        7
    );
}

#[test]
fn longer_checkpoint_recovers_evidence_beyond_the_resident_window() {
    use crate::generated::{EpisodeHistoryCheckpointV1, EpisodeHistoryRecordsV1};
    use conduit_plot::rust_binding::BoundedSequence;

    let mut composer = EpisodeComposer::new();
    composer.admit_context(&context(2, "Pete")).unwrap();
    let mut resident = EpisodeMemoryCell::new().unwrap();
    let mut history = BoundedSequence::new();
    for index in 1..=8 {
        let text = if index == 1 {
            "cobalt heron".into()
        } else {
            alloc::format!("observed entry {index}")
        };
        episode(&mut composer, &mut resident, &text, true, "Yes.");
        let current = EpisodeMemoryState::decode(resident.current()).unwrap();
        history
            .push(current.memories().get().as_slice().last().unwrap().clone())
            .unwrap();
    }
    let current = EpisodeMemoryState::decode(resident.current()).unwrap();
    assert_eq!(*current.memories().get().as_slice()[0].episode(), 5);
    assert!(history.push(history.as_slice()[0].clone()).is_err());

    let upgraded =
        crate::episode_loop::episode_history_checkpoint::upgrade(resident.current()).unwrap();
    let migrated = EpisodeHistoryCheckpointV1::decode(&upgraded).unwrap();
    assert_eq!(migrated.owner(), current.owner());
    assert_eq!(migrated.completed(), current.completed());
    assert_eq!(
        migrated.memories().get().as_slice(),
        current.memories().get().as_slice()
    );

    let checkpoint = EpisodeHistoryCheckpointV1::new(
        8,
        EpisodeHistoryRecordsV1::new(history).unwrap(),
        current.owner().clone(),
    )
    .unwrap();
    let encoded = checkpoint.clone().encode().unwrap();
    assert!(encoded.len() <= 16_384);
    let restored = crate::episode_loop::episode_history_checkpoint::recover(&encoded).unwrap();
    let first = restored.memories().get().as_slice()[0].clone();
    let invalid = EpisodeHistoryCheckpointV1::new(
        8,
        EpisodeHistoryRecordsV1::new(
            BoundedSequence::try_from_iter([first.clone(), first]).unwrap(),
        )
        .unwrap(),
        restored.owner().clone(),
    )
    .unwrap()
    .encode()
    .unwrap();
    assert_eq!(
        crate::episode_loop::episode_history_checkpoint::recover(&invalid),
        Err(EpisodeRefusal::MemoryOutOfOrder)
    );
    assert_eq!(
        crate::episode_loop::episode_history_checkpoint::recover(&vec![0; 8_193]),
        Err(EpisodeRefusal::MemoryMalformed)
    );
    assert_eq!(restored, checkpoint);
    assert_eq!(restored.owner(), current.owner());
    assert_eq!(*restored.memories().get().as_slice()[0].episode(), 1);
    assert_eq!(
        crate::episode_loop::select_history_for_proof(
            "cobalt heron",
            restored.memories().get().as_slice()
        ),
        [1]
    );
    assert!(crate::episode_loop::select_history_for_proof(
        "cobalt heron",
        current.memories().get().as_slice()
    )
    .is_empty());
    let query = EpisodeObservation::decode(&observation(
        "question",
        "What was the cobalt heron?",
        false,
    ))
    .unwrap();
    let mut restarted = EpisodeComposer::new();
    restarted.admit_context(&context(2, "Pete")).unwrap();
    restarted
        .compose_from_history(query.clone(), &encoded)
        .unwrap();
    assert!(restarted.request().len() <= MAXIMUM_EPISODE_PROMPT_BYTES);
    let prompt: serde_json::Value = serde_json::from_slice(restarted.request()).unwrap();
    let recalled = prompt["recalled"].as_array().unwrap();
    assert_eq!(recalled.len(), 1);
    assert_eq!(recalled[0]["observation"]["content"], "cobalt heron");
    let pending = crate::EpisodePending::decode(restarted.pending()).unwrap();
    assert_eq!(*pending.episode(), 9);
    assert_eq!(*pending.recalled().get().as_slice()[0].episode(), 1);
    let mut wrong_wake = EpisodeComposer::new();
    wrong_wake.admit_context(&context(3, "Pete")).unwrap();
    assert_eq!(
        wrong_wake.compose_from_history(query, &encoded),
        Err(EpisodeRefusal::ContextChangedIdentity)
    );
    assert!(EpisodeMemoryCell::from_checkpoint(&encoded).is_err());
}
