//! Persistent equipment must not retain a preceding call's recognition artifacts.
use super::tests::{discover, fixture, pcm};
use super::*;
use std::{fs, os::unix::fs::PermissionsExt};

#[test]
fn completed_call_cannot_supply_previous_transcript_to_next_call() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
out=
while [ $# -gt 0 ]; do
  if [ "$1" = --output-file ]; then out=$2; shift 2; else shift; fi
done
if [ ! -f "$0.first" ]; then
  printf 'First turn\n' > "${out}.txt"
  touch "$0.first"
fi
exit 0
"#,
    );
    let mut adapter = discover(&executable, &model)
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
        .unwrap();
    let audio = pcm(&[1, 2]);
    let language = crate::hosted_language::tests::request("language/english");
    assert!(adapter.recognize(&audio, &language, || false).is_ok());
    assert!(matches!(
        adapter.recognize(&audio, &language, || false),
        Err(WhisperFailure::ReadFailed)
    ));
    assert!(adapter.take_receipt().is_none());
    assert_eq!(fs::read_dir(&adapter.workspace).unwrap().count(), 0);
    assert_eq!(
        fs::metadata(&adapter.workspace)
            .unwrap()
            .permissions()
            .mode()
            & 0o077,
        0
    );
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failing_or_cancelled_call_clears_old_evidence_and_retires_private_files() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
out=
while [ $# -gt 0 ]; do
  if [ "$1" = --output-file ]; then out=$2; shift 2; else shift; fi
done
printf 'turn text\n' > "${out}.txt"
[ ! -f "$0.fail" ]
"#,
    );
    let mut adapter = discover(&executable, &model)
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
        .unwrap();
    let evidence = adapter.enable_evidence_text();
    let audio = pcm(&[1, 2]);
    let language = crate::hosted_language::tests::request("language/english");
    adapter.recognize(&audio, &language, || false).unwrap();
    assert!(!evidence.bytes().unwrap().is_empty());
    assert_eq!(fs::read_dir(&adapter.workspace).unwrap().count(), 0);
    fs::write(executable.with_extension("fail"), b"fail next call").unwrap();
    assert!(matches!(
        adapter.recognize(&audio, &language, || false),
        Err(WhisperFailure::ProviderLost)
    ));
    assert!(adapter.take_receipt().is_none());
    assert!(evidence.bytes().unwrap().is_empty());
    assert_eq!(fs::read_dir(&adapter.workspace).unwrap().count(), 0);
    assert!(matches!(
        adapter.recognize(&audio, &language, || true),
        Err(WhisperFailure::Cancelled)
    ));
    assert_eq!(fs::read_dir(&adapter.workspace).unwrap().count(), 0);
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn verification_yields_before_spawn_and_cancellation_releases_the_turn() {
    let (root, executable, model) = fixture("#!/bin/sh\ntouch \"$0.started\"\nexit 1\n");
    fs::write(&model, vec![7; 3 * 65536 + 1]).unwrap();
    let mut adapter = discover(&executable, &model)
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
        .unwrap();
    let audio = pcm(&[1, 2]);
    let clip = conduit_audio::encode_pcm_clip(&[&audio]).unwrap();
    let request = crate::hosted_language::tests::request("language/english");
    for _ in 0..2 {
        let mut progress = adapter.begin_clip(&clip, &request, || false).unwrap();
        // One executable read and three model reads still leave one byte.
        for _ in 0..4 {
            let RecognitionProgress::Pending(call) = progress else {
                panic!("early completion")
            };
            assert!(!call.waiting_on_child());
            progress = call.poll(&mut adapter, false).unwrap();
        }
        let RecognitionProgress::Pending(call) = progress else {
            panic!("early completion")
        };
        assert!(!call.waiting_on_child());
        assert!(matches!(
            call.poll(&mut adapter, true),
            Err(WhisperFailure::Cancelled)
        ));
        assert!(!root.join("whisper-cli.started").exists());
        assert!(adapter.take_receipt().is_none());
        assert!(!adapter.workspace.join("turn").exists());
    }
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn replacement_after_executable_check_cannot_launch_the_new_path() {
    let (root, executable, model) = fixture("#!/bin/sh\nexit 1\n");
    let mut adapter = discover(&executable, &model)
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
        .unwrap();
    let audio = pcm(&[1, 2]);
    let clip = conduit_audio::encode_pcm_clip(&[&audio]).unwrap();
    let request = crate::hosted_language::tests::request("language/english");
    let RecognitionProgress::Pending(call) = adapter.begin_clip(&clip, &request, || false).unwrap()
    else {
        panic!("expected verification")
    };
    let progress = call.poll(&mut adapter, false).unwrap();
    let other = root.join("replacement");
    fs::write(&other, "#!/bin/sh\nexit 2\n").unwrap();
    fs::set_permissions(&other, fs::Permissions::from_mode(0o700)).unwrap();
    fs::rename(other, &executable).unwrap();
    assert_eq!(
        adapter.wait_for_recognition(progress, || false),
        Err(WhisperFailure::ProviderChanged)
    );
    assert!(adapter.take_receipt().is_none());
    drop(adapter);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn capture_overlap_rechecks_both_paths_and_cannot_reuse_a_preceding_scan() {
    for replace_executable in [false, true] {
        let (root, executable, model) = fixture("#!/bin/sh\ntouch \"$0.launched\"\nexit 1\n");
        fs::write(&model, vec![42; 131_073]).unwrap();
        let mut adapter = discover(&executable, &model)
            .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
            .unwrap();
        let clip = conduit_audio::encode_pcm_clip(&[&pcm(&[1, 2])]).unwrap();
        let request = crate::hosted_language::tests::request("language/english");
        let mut incoming = adapter.incoming_clip().unwrap();
        assert!(incoming.poll_verification().unwrap().is_pending());
        drop(incoming);
        let mut incoming = adapter.incoming_clip().unwrap();
        for _ in 0..2 {
            assert!(incoming.poll_verification().unwrap().is_pending());
        }
        assert!(incoming.poll_verification().unwrap().is_ready());
        assert!(incoming.poll_verification().unwrap().is_ready());
        let path = if replace_executable {
            &executable
        } else {
            &model
        };
        let replacement = root.join("replacement");
        fs::copy(path, &replacement).unwrap();
        fs::rename(replacement, path).unwrap();
        assert!(matches!(
            incoming.recognize_clip(&clip, &request, || false),
            Err(WhisperFailure::ProviderChanged)
        ));
        assert!(!root.join("whisper-cli.launched").exists());
        assert!(adapter.take_receipt().is_none());
        assert_eq!(fs::read_dir(&adapter.workspace).unwrap().count(), 0);
        drop(adapter);
        fs::remove_dir_all(root).unwrap();
    }
}
