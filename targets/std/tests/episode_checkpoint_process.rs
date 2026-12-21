//! Two independent processes exercise the production episode journal and recall.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use conduit_body::{Body, BodyConversationContext, BodyConversationContextBasis};
use conduit_chat::{
    decode_episode_checkpoint, encode_body_conversation_context, EpisodeComposer,
    EpisodeMemoryCell, EpisodeObservation, EpisodeOutcome, EpisodePending, EpisodeRecall,
    EpisodeRecord, MAXIMUM_EPISODE_CHECKPOINT_BYTES,
};
use conduit_core::{
    CheckedPlotId, SignId, SourceDocumentId, StructuredFieldValue, StructuredInfoValue,
    StructuredInfoValueShape,
};
use conduit_plot::rust_binding::{BoundedSequence, NativeRustBinding};
use conduit_std_host::{
    episode_checkpoint::EpisodeCheckpointResidence,
    state_value::{DurableStateBinding, FileDurableStateResidence},
};

const ROOT: &str = "CONDUIT_EPISODE_PROCESS_PROOF_ROOT";
const STAGE: &str = "CONDUIT_EPISODE_PROCESS_PROOF_STAGE";
const WRITER_EXIT_BEFORE_CLEANUP: i32 = 23;

#[test]
fn fresh_process_recalls_older_evidence_from_disk() {
    let root = JournalDirectory::new("current");
    let binary = std::env::current_exe().unwrap();

    for stage in ["write", "recover"] {
        let output = Command::new(&binary)
            .args([
                "--ignored",
                "--exact",
                "episode_checkpoint_process_child",
                "--nocapture",
            ])
            .env(ROOT, &root.0)
            .env(STAGE, stage)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let expected_exit = if stage == "write" {
            output.status.code() == Some(WRITER_EXIT_BEFORE_CLEANUP)
        } else {
            output.status.success() && stdout.contains("1 passed")
        };
        assert!(
            expected_exit,
            "{stage}: {stdout}\n{}",
            String::from_utf8_lossy(&output.stderr),
        );
        assert!(stdout.contains(&format!("episode checkpoint {stage}:")));
        println!("{stdout}");
    }
}

#[test]
fn older_four_record_journal_migrates_once_with_exact_outcome() {
    let root = JournalDirectory::new("legacy");
    let context = context();
    let mut cell = EpisodeMemoryCell::new().unwrap();
    let current = decode_episode_checkpoint(
        cell.apply(&lost_episode(&context, 1, "hallway switch COPPER KITE"))
            .unwrap(),
    )
    .unwrap();
    let previous_type = conduit_chat::episode_checkpoint_v3_type();
    let stored = EpisodeRecall::new(
        BoundedSequence::try_from_iter([current.memories().get()[0].clone()]).unwrap(),
    )
    .unwrap()
    .into_structured()
    .unwrap();

    let value = current.clone().into_structured().unwrap();
    let StructuredInfoValueShape::Record(fields) = value.shape() else {
        panic!("current checkpoint record");
    };
    let previous_fields = fields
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
        .collect();
    let previous = StructuredInfoValue::record(previous_type.clone(), previous_fields)
        .unwrap()
        .canonical_bytes()
        .unwrap();
    let legacy = FileDurableStateResidence::open(
        &root.0,
        DurableStateBinding {
            body: context.body_id.as_str().into(),
            state: format!("body/episode-checkpoint/{}", context.wake_id.as_str()).into(),
            value_kind: previous_type.profile().unwrap().value_kind().clone(),
            maximum_value_bytes: 4096,
        },
    )
    .unwrap();
    legacy.commit(1, &previous).unwrap();
    drop(legacy);
    for _ in 0..2 {
        let journal = EpisodeCheckpointResidence::open(&root.0, &context).unwrap();
        let recovered = decode_episode_checkpoint(&journal.recover_seed().unwrap()).unwrap();
        assert_eq!(recovered.completed(), current.completed());
        assert_eq!(recovered.owner(), current.owner());
        assert_eq!(recovered.memories(), current.memories());
        assert_eq!(
            recovered.retention(),
            &conduit_chat::EpisodeRetentionUpdate::Unknown
        );
    }
}

#[test]
#[ignore = "spawned with a private journal by fresh_process_recalls_older_evidence_from_disk"]
fn episode_checkpoint_process_child() {
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    let context = context();
    match std::env::var(STAGE).unwrap().as_str() {
        "write" => write_history(&root, &context),
        "recover" => recover_history(&root, &context),
        other => panic!("unexpected checkpoint proof stage {other}"),
    }
}

fn write_history(root: &Path, context: &BodyConversationContext) {
    let journal = EpisodeCheckpointResidence::open(root, context).unwrap();
    let seed = journal.recover_seed().unwrap();
    let mut cell = EpisodeMemoryCell::from_checkpoint(&seed).unwrap();
    for (index, content) in [
        "hallway switch COPPER KITE",
        "cedar bench",
        "cobalt latch",
        "amber lamp",
        "maple table",
        "paper lantern",
    ]
    .into_iter()
    .enumerate()
    {
        let record = lost_episode(context, (index + 1) as u64, content);
        let checkpoint = cell.apply(&record).unwrap();
        journal.commit(checkpoint).unwrap();
        cell.commit();
    }
    assert!(cell.current().len() <= MAXIMUM_EPISODE_CHECKPOINT_BYTES);
    let uncommitted = lost_episode(context, 7, "uncommitted signal");
    cell.apply(&uncommitted).unwrap();
    println!(
        "episode checkpoint write: pid={} bytes={}",
        std::process::id(),
        cell.current().len()
    );
    std::io::stdout().flush().unwrap();
    // The writer leaves the journal in scope and skips its destructors.
    std::process::exit(WRITER_EXIT_BEFORE_CLEANUP);
}

fn lost_episode(context: &BodyConversationContext, episode: u64, content: &str) -> Vec<u8> {
    let observation =
        EpisodeObservation::new(content.into(), format!("observation/{episode}"), true).unwrap();
    let outcome =
        EpisodeOutcome::provider_lost(format!("attempt/{episode}"), "provider/original".into())
            .unwrap();
    EpisodeRecord::new(
        context.body_id.as_str().into(),
        episode,
        None,
        observation,
        outcome,
        EpisodeRecall::new(BoundedSequence::new()).unwrap(),
        true,
        context.wake_id.as_str().into(),
        context.wake_sequence,
    )
    .unwrap()
    .encode()
    .unwrap()
}

fn recover_history(root: &Path, context: &BodyConversationContext) {
    let journal = EpisodeCheckpointResidence::open(root, context).unwrap();
    let checkpoint = journal.recover_seed().unwrap();
    let recovered = decode_episode_checkpoint(&checkpoint).unwrap();
    assert_eq!(*recovered.completed(), 6);
    assert_eq!(recovered.memories().get().len(), 6);
    let conduit_chat::EpisodeRetentionUpdate::Committed(update) = recovered.retention() else {
        panic!("the checkpoint must carry the last committed retention update");
    };
    assert!(*update.retained_current());
    assert_eq!(*update.evicted_by_count(), None);
    assert!(update.evicted_by_bytes().get().is_empty());
    let mut composer = EpisodeComposer::new();
    composer
        .admit_context(&encode_body_conversation_context(context).unwrap())
        .unwrap();
    composer
        .compose_episode(
            EpisodeObservation::new("hallway switch".into(), "observation/recall".into(), false)
                .unwrap(),
            &checkpoint,
            Some(br#"{"revision":7,"provenance_revision":"process-proof","evidence":[]}"#),
        )
        .unwrap();
    let request = EpisodePending::decode(composer.pending()).unwrap();
    assert_eq!(*request.episode(), 7);
    let [oldest] = request.recalled().get().as_slice() else {
        panic!("only the relevant older observation should enter the request");
    };
    assert_eq!(*oldest.episode(), 1);
    assert_eq!(oldest.observation().identity(), "observation/1");
    assert_eq!(oldest.observation().content(), "hallway switch COPPER KITE");
    assert_eq!(
        *oldest.outcome(),
        EpisodeOutcome::provider_lost("attempt/1".into(), "provider/original".into()).unwrap()
    );
    println!(
        "episode checkpoint recover: pid={} bytes={}",
        std::process::id(),
        checkpoint.len()
    );
}

fn context() -> BodyConversationContext {
    let body = Body::born(
        SourceDocumentId::from("source/episode-process"),
        CheckedPlotId::from("checked/episode-process"),
        1,
        SignId::from("sign/episode-process/born"),
    )
    .unwrap();
    let (_, wake) = body
        .wake(1, SignId::from("sign/episode-process/wake"))
        .unwrap();
    BodyConversationContext {
        schema: "conduit.body/conversation-context-value@2".into(),
        display_name: "Pete Oakesworth".into(),
        body_id: wake.body_id.clone(),
        wake_id: wake.wake_id.clone(),
        wake_sequence: 1,
        basis: BodyConversationContextBasis {
            body_id: wake.body_id,
            wake_id: wake.wake_id,
            wake_sequence: 1,
            revision: 1,
        },
        hosts: vec![],
        active_plots: vec![],
        current_plan_id: None,
        active_play_id: None,
        lines: vec![],
        recent_sign_ids: vec![],
    }
}

struct JournalDirectory(PathBuf);

impl JournalDirectory {
    fn new(profile: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "conduit-episode-process-{profile}-{}",
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
}

impl Drop for JournalDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
