//! Real chunk/catalogue publication survives loss of all parent-side preparation.
//! The child has fresh process/Boot custody. Acquisition, grants and the retained
//! expected pending bytes are CPU fixtures; neither files nor matching grant ACK.
use super::*;
use std::process::Command;

#[test]
fn stored_recording_chain_reopens_and_matches_in_fresh_process() {
    let Chain {
        root,
        body,
        catalogue_reference,
        pending,
        next_sequence,
        history,
        ..
    } = chain(false);
    let law = matching::law::compile();
    let expected = matching::facts::pending_value(
        matching::facts::field(&law.program.input_type, "pending"),
        &pending,
    )
    .canonical_bytes()
    .unwrap();
    let mut history = history.expect("actual publication lifecycle witnesses");
    assert_eq!(history.body(), &body);
    let compacted = history.compact_and_checkpoint(root.path());
    assert_eq!(compacted.body_id, body.body_id);
    std::fs::write(
        root.path().join("recording-catalogue.ref"),
        catalogue_reference.encode().unwrap(),
    )
    .unwrap();
    std::fs::write(root.path().join("recording-pending.info"), expected).unwrap();
    std::fs::write(
        root.path().join("recording-sequence"),
        next_sequence.to_string(),
    )
    .unwrap();
    drop((body, compacted, pending, law, catalogue_reference, history));
    let before = residence::images(root.path());
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "recording::recovery::fresh_process_recording_chain",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("CONDUIT_RECORDING_CHAIN_CHILD", root.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;")));
    print!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(
        residence::images(root.path()),
        before,
        "fresh-process recovery and reads preserve every original file"
    );
    println!("fresh recording chain: recovered catalogue, validated original stored chunk and matched actual Current");
}

#[test]
#[ignore = "invoked by stored_recording_chain_reopens_and_matches_in_fresh_process"]
fn fresh_process_recording_chain() {
    let directory =
        std::env::var_os("CONDUIT_RECORDING_CHAIN_CHILD").expect("parent-owned directory");
    let root = Path::new(&directory);
    let mut history = history::History::open(root);
    let original = history.body().clone();
    let expected_body = original.body_id.clone();
    // These parent witnesses assert the result; they do not initialize storage,
    // authenticate a producer, choose a new reference or update the seed.
    let expected_reference =
        BoundedResourceRef::decode(&std::fs::read(root.join("recording-catalogue.ref")).unwrap())
            .unwrap();
    let sequence: u64 = std::fs::read_to_string(root.join("recording-sequence"))
        .unwrap()
        .parse()
        .unwrap();
    // The selected read Source loads the existing catalogue seed and the file
    // in one ordinary Play. Its reference Fore has no cord into that seed.
    // Original completed Wakes remain in the validated synced biography archive;
    // all five Waves retain the unchanged finite active Body sign bound.
    let (retained, catalog_json, current) = readback_current(
        root,
        original,
        &expected_reference,
        sequence,
        Some(&expected_reference),
    );
    retained.record(&mut history);
    let recovered = reference_from_current(&current);
    let mut catalogue_reader = catalogue::PreparedRecordingCatalogReader::default();
    catalogue_reader
        .read(std::str::from_utf8(&catalog_json).unwrap())
        .unwrap();
    assert_eq!(catalogue_reader.len(), 1);
    let chunk_reference =
        BoundedResourceRef::decode(catalogue_reader.encoded_reference(0).unwrap()).unwrap();
    assert_ne!(chunk_reference, recovered);
    let (retained, chunk_json, unchanged_current) = readback_current(
        root,
        retained.body,
        &chunk_reference,
        sequence + 1,
        Some(&recovered),
    );
    retained.record(&mut history);
    assert_eq!(unchanged_current, current);
    // Independently retained original acquisition/context fixture. Pending facts
    // are rederived from validated stored bytes and the actual recovered refs.
    let chunk = Chunk::new(1);
    let mut reader = chunk.validate_content(&chunk_json);
    let pending = chunk.pending(&mut reader, chunk_reference, recovered);
    let law = matching::law::compile();
    let actual_pending = matching::facts::pending_value(
        matching::facts::field(&law.program.input_type, "pending"),
        &pending,
    )
    .canonical_bytes()
    .unwrap();
    assert_eq!(
        actual_pending,
        std::fs::read(root.join("recording-pending.info")).unwrap()
    );
    let candidate = matching::law::candidate(&law.program, &pending, &current);
    let (retained, matched, staged, wake) =
        matching::play::run_recorded(&law, retained.body, sequence + 2, candidate);
    history.before_wake(staged);
    history.after_run(retained.clone(), wake);
    assert_eq!(history.body(), &retained);
    history.assert_valid();
    assert_eq!(retained.body_id, expected_body);
    assert_eq!(
        matched,
        matching::facts::expected(&law.program, Some(&pending))
    );
}
