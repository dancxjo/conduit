//! Durable recall of successful and unsuccessful selected episodes.
use super::*;

#[test]
fn pete_recalls_a_committed_checkpoint_in_a_replacement_play() {
    assert_checkpoint_recall(false, false, &[]);
}
#[test]
fn pete_recalls_observation_after_provider_loss_and_checkpoint_recovery() {
    assert_checkpoint_recall(true, false, &[]);
}

const NEWER_OBSERVATIONS: &[&str] = &[
    "The cedar bench is polished.",
    "A cobalt latch arrived.",
    "An amber lamp is nearby.",
    "The maple table is smooth.",
    "A paper lantern is folded.",
];

#[test]
#[ignore = "requires a running loopback Ollama with gemma3:latest already installed"]
fn live_pete_recalls_observation_retained_during_provider_loss() {
    assert_checkpoint_recall(true, true, NEWER_OBSERVATIONS);
}

#[test]
fn pete_recalls_a_relevant_episode_after_five_newer_retained_frames() {
    assert_checkpoint_recall(true, false, NEWER_OBSERVATIONS);
}

fn assert_checkpoint_recall(provider_lost: bool, live_recovery: bool, later_observations: &[&str]) {
    use conduit_chat::{initial_episode_memory, EpisodeMemoryState};
    use conduit_std_host::episode_checkpoint::EpisodeCheckpointResidence;
    use conduit_std_host::{ExternalForeDelivery, ExternalForeOutputAdapter};

    const RESUMABLE: &str = include_str!("../../../../plots/pete-cognition-resumable/main.conduit");
    struct DurableOutput<'a> {
        journal: &'a EpisodeCheckpointResidence,
        episodes: Vec<ExternalForeDelivery>,
    }
    impl ExternalForeOutputAdapter for DurableOutput<'_> {
        fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
            if output.front_port_id.as_str() == "checkpoints" {
                self.journal.commit(&output.bytes)?;
            } else {
                self.episodes.push(output);
            }
            Ok(())
        }
    }
    let directory = std::env::temp_dir().join(format!(
        "conduit-pete-checkpoint-{}-{provider_lost}-{live_recovery}-{}",
        std::process::id(),
        later_observations.len(),
    ));
    std::fs::create_dir(&directory).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let directory = Cleanup(directory);
    let context = common::context();
    let journal = EpisodeCheckpointResidence::open(&directory.0, &context).unwrap();
    let (model, _) = common::fenced_model_with_terminal(provider_lost.then_some((
        1,
        conduit_std_host::hosted_local_model::LocalModelAdapterTerminal::ProviderLost,
    )));
    let empty = journal.recover_seed().unwrap();
    assert_eq!(empty, initial_episode_memory());
    let mut harness = pete_harness_for(model, RESUMABLE, "pete-cognition-resumable", Some(&empty));
    let mut incoming = inputs(&[]);
    incoming.push(frame_input(frame(
        1,
        "The hallway switch label is COPPER KITE.",
        true,
    )));
    for (offset, text) in later_observations.iter().enumerate() {
        incoming.push(frame_input(frame(offset as u64 + 2, text, true)));
    }
    let completed_before_resume = later_observations.len() as u64 + 1;
    let mut collector = DurableOutput {
        journal: &journal,
        episodes: Vec::new(),
    };
    let first = run(
        &mut harness,
        &incoming,
        &mut collector,
        &RunControl::default(),
    )
    .unwrap();
    assert_eq!(terminal(&first), &TerminalDisposition::Completed);
    let completed = records(&collector.episodes);
    assert_eq!(completed.len() as u64, completed_before_resume);
    assert!(completed.iter().all(|episode| *episode.retained()));
    assert_eq!(completed[0].response().is_none(), provider_lost);
    drop(collector);
    drop(journal);

    let journal = EpisodeCheckpointResidence::open(&directory.0, &context).unwrap();
    let restored = journal.recover_seed().unwrap();
    assert_eq!(
        *EpisodeMemoryState::decode(&restored).unwrap().completed(),
        completed_before_resume
    );
    let saved = EpisodeMemoryState::decode(&restored).unwrap();
    assert_eq!(saved.memories().get().len() as u64, completed_before_resume);
    assert_eq!(
        saved.memories().get()[0].response().is_none(),
        provider_lost
    );
    let first_plan = harness.plan_id.clone();
    let model = if live_recovery {
        let model = ollama_episode_model();
        instruction_contract::receipt(model.as_ref(), RESUMABLE);
        model
    } else {
        common::fenced_model().0
    };
    let mut harness = pete_harness_for(
        model,
        RESUMABLE,
        "pete-cognition-resumable",
        Some(&restored),
    );
    let mut incoming = inputs(&[]);
    incoming.push(frame_input(frame(
        completed_before_resume + 1,
        "What was the hallway switch label?",
        false,
    )));
    if live_recovery {
        incoming.push(frame_input(frame(
            completed_before_resume + 2,
            "What was the model provider outcome for the hallway switch label observation?",
            false,
        )));
    }
    assert_ne!(first_plan, harness.plan_id);
    let mut collector = DurableOutput {
        journal: &journal,
        episodes: Vec::new(),
    };
    let second = run(
        &mut harness,
        &incoming,
        &mut collector,
        &RunControl::default(),
    )
    .unwrap();
    assert_eq!(terminal(&second), &TerminalDisposition::Completed);
    let first_play = first.kernel.unwrap().active_play_id;
    let second_play = second.kernel.unwrap().active_play_id;
    assert_ne!(first_play, second_play);
    let episodes = records(&collector.episodes);
    assert_eq!(
        *EpisodeMemoryState::decode(&journal.recover_seed().unwrap())
            .unwrap()
            .completed(),
        completed_before_resume + if live_recovery { 2 } else { 1 }
    );
    assert_eq!(episodes.len(), if live_recovery { 2 } else { 1 });
    let episode = &episodes[0];
    assert_eq!(*episode.episode(), completed_before_resume + 1);
    assert_eq!(episode.recalled().get().len(), 1);
    assert_eq!(*episode.recalled().get()[0].episode(), 1);
    assert_eq!(
        episode.recalled().get()[0].response().is_none(),
        provider_lost
    );
    assert_eq!(
        episode.recalled().get()[0].outcome(),
        completed[0].outcome()
    );
    let historical: serde_json::Value =
        serde_json::from_str(episode.recalled().get()[0].evidence().as_ref().unwrap()).unwrap();
    let historical = &historical["historical_evidence"];
    assert_eq!(historical["original_provenance"]["revision"], 1);
    assert_eq!(
        historical["evidence"][0]["sources"][0]["sign"],
        "utterance/1"
    );
    let recalled_answer = episode.response().unwrap().content();
    assert!(recalled_answer.contains("COPPER KITE"), "{recalled_answer}");
    if live_recovery {
        let answer = episodes[1].response().unwrap().content();
        println!("Recalled provider outcome: {answer}");
        assert!(answer.contains("provider_lost"), "{answer}");
    }
    println!(
        "CONDUIT_PLOT_EVIDENCE={{\"plan_id\":\"{}\",\"play_id\":\"{}\",\"workload_revision\":null}}",
        harness.plan_id,
        second_play.as_str()
    );
}

#[test]
fn pete_checkpoint_keeps_an_answering_experience_after_retaining_its_followup_question() {
    const SOURCE: &str = include_str!("../../../../plots/pete-cognition-resumable/main.conduit");
    let initial = conduit_chat::initial_episode_memory();
    let mut harness = pete_harness_for(
        common::fenced_model().0,
        SOURCE,
        "pete-cognition-resumable",
        Some(&initial),
    );
    let mut incoming = inputs(&[]);
    incoming.extend([
        frame_input(frame(1, "The hallway switch label is COPPER KITE.", true)),
        frame_input(frame(2, "What was the hallway switch label?", true)),
    ]);
    let mut collector = Collector::default();
    let report = run(
        &mut harness,
        &incoming,
        &mut collector,
        &RunControl::default(),
    )
    .unwrap();
    assert_eq!(terminal(&report), &TerminalDisposition::Completed);
    let checkpoint = collector
        .0
        .iter()
        .rev()
        .find(|item| item.front_port_id.as_str() == "checkpoints")
        .unwrap()
        .bytes
        .to_vec();
    let state = conduit_chat::decode_episode_checkpoint(&checkpoint).unwrap();
    assert_eq!(
        state
            .memories()
            .get()
            .iter()
            .map(|memory| *memory.episode())
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
    let first_plan = harness.plan_id;
    let mut resumed = pete_harness_for(
        common::fenced_model().0,
        SOURCE,
        "pete-cognition-resumable",
        Some(&checkpoint),
    );
    assert_ne!(first_plan, resumed.plan_id);
    let mut incoming = inputs(&[]);
    incoming.push(frame_input(frame(
        3,
        "What was the hallway switch label?",
        false,
    )));
    let mut collector = Collector::default();
    let report = run(
        &mut resumed,
        &incoming,
        &mut collector,
        &RunControl::default(),
    )
    .unwrap();
    assert_eq!(terminal(&report), &TerminalDisposition::Completed);
    let episode = collector
        .0
        .iter()
        .find(|item| item.front_port_id.as_str() == "episodes")
        .unwrap();
    let episode = conduit_chat::EpisodeRecord::decode(&episode.bytes).unwrap();
    assert_eq!(*episode.episode(), 3);
    assert!(episode
        .recalled()
        .get()
        .iter()
        .any(|memory| *memory.episode() == 1));
}

#[test]
fn pete_checkpoint_upgrades_a_four_record_residence_without_losing_provenance() {
    use conduit_chat::{
        decode_episode_checkpoint, episode_checkpoint_v3_type, EpisodeRecall,
        EpisodeRetentionUpdate,
    };
    use conduit_core::{StructuredFieldValue, StructuredInfoValue, StructuredInfoValueShape};
    use conduit_plot::rust_binding::BoundedSequence;
    use conduit_std_host::{
        episode_checkpoint::EpisodeCheckpointResidence,
        state_value::{DurableStateBinding, FileDurableStateResidence},
    };
    const SOURCE: &str = include_str!("../../../../plots/pete-cognition-resumable/main.conduit");
    let initial = conduit_chat::initial_episode_memory();
    let mut harness = pete_harness_for(
        common::fenced_model().0,
        SOURCE,
        "pete-cognition-resumable",
        Some(&initial),
    );
    let mut incoming = inputs(&[]);
    incoming.push(frame_input(frame(
        1,
        "The hallway label is COPPER KITE.",
        true,
    )));
    let mut collector = Collector::default();
    run(
        &mut harness,
        &incoming,
        &mut collector,
        &RunControl::default(),
    )
    .unwrap();
    let checkpoint = collector
        .0
        .iter()
        .rev()
        .find(|item| item.front_port_id.as_str() == "checkpoints")
        .unwrap()
        .bytes
        .to_vec();
    let current = decode_episode_checkpoint(&checkpoint).unwrap();
    let stored = EpisodeRecall::new(
        BoundedSequence::try_from_iter(current.memories().get().iter().cloned()).unwrap(),
    )
    .unwrap()
    .into_structured()
    .unwrap();
    let value = current.clone().into_structured().unwrap();
    let StructuredInfoValueShape::Record(fields) = value.shape() else {
        panic!("expected checkpoint record");
    };
    let previous_type = episode_checkpoint_v3_type();
    let previous_checkpoint = StructuredInfoValue::record(
        previous_type.clone(),
        fields
            .iter()
            .filter(|field| field.name() != "retention")
            .map(|field| {
                let value = if field.name() == "memories" {
                    stored.clone()
                } else {
                    field.value().clone()
                };
                StructuredFieldValue::new(field.name(), value).unwrap()
            })
            .collect(),
    )
    .unwrap()
    .canonical_bytes()
    .unwrap();
    assert!(previous_checkpoint.len() <= 4_096);
    let context = common::context();
    let directory = std::env::temp_dir().join(format!(
        "conduit-episode-current-profile-upgrade-{}",
        std::process::id()
    ));
    std::fs::create_dir(&directory).unwrap();
    let previous = FileDurableStateResidence::open(
        &directory,
        DurableStateBinding {
            body: context.body_id.as_str().into(),
            state: format!("body/episode-checkpoint/{}", context.wake_id.as_str()).into(),
            value_kind: previous_type.profile().unwrap().value_kind().clone(),
            maximum_value_bytes: 4_096,
        },
    )
    .unwrap();
    previous.commit(1, &previous_checkpoint).unwrap();
    for _ in 0..2 {
        let journal = EpisodeCheckpointResidence::open(&directory, &context).unwrap();
        let restored = decode_episode_checkpoint(&journal.recover_seed().unwrap()).unwrap();
        assert_eq!(restored.completed(), current.completed());
        assert_eq!(restored.owner(), current.owner());
        assert_eq!(restored.memories(), current.memories());
        assert_eq!(restored.retention(), &EpisodeRetentionUpdate::Unknown);
    }
    std::fs::remove_dir_all(directory).unwrap();
}
