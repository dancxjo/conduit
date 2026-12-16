use super::super::tests::{discover, fixture, pcm};
use super::super::WhisperLimits;
use super::*;
use std::{
    thread,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
#[test]
fn unconfirmed_join_keeps_the_image_charge_while_joined_panic_releases_it() {
    use crate::kernel_preparation::image_test_fixture;
    let mut host = crate::StdHost::new();
    host.kernel_resources
        .bind_image_bounds(&image_test_fixture::bounds())
        .unwrap();
    let memory = host.kernel_resources.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let bytes = 256;
    let lease = host.kernel_resources.fund_tick_preparation(bytes).unwrap();
    let retained = lease_after_join(
        Some(lease),
        Err(OwnedLinuxThreadJoinFailure::TerminationUnknown),
    );
    assert_eq!(memory.load(Ordering::Acquire), baseline + bytes);
    assert!(retained.is_some());
    // The injected unknown result did not actually start an OS thread.
    drop(retained);
    let lease = host.kernel_resources.fund_tick_preparation(bytes).unwrap();
    let thread =
        JoinHandle::spawn_bounded(LAUNCH_STACK_BYTES, MAXIMUM_LAUNCH_MAPPING_BYTES, |_| {
            panic!("joined test worker panic")
        })
        .unwrap();
    let result = thread.join_with_status();
    assert_eq!(result, Err(OwnedLinuxThreadJoinFailure::Panicked));
    assert!(lease_after_join(Some(lease), result).is_none());
    assert_eq!(memory.load(Ordering::Acquire), baseline);
}

#[cfg(target_os = "linux")]
#[test]
fn launch_preparation_shares_coverage_and_fits_declared_storage() {
    let (root, executable, model) = fixture("#!/bin/sh\nexit 1\n");
    let adapter = discover(&executable, &model)
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
        .unwrap();
    let language = crate::hosted_language::tests::request("language/english");
    let input = conduit_audio::MAXIMUM_PCM_CLIP_BYTES;
    let unsupported = crate::hosted_language::tests::request("language/french");
    assert!(WhisperWindowWorker::prepare(&adapter, &unsupported, input).is_err());
    assert_eq!(Arc::strong_count(&adapter.discovery), 1);

    let heap_limit = WhisperWindowWorker::preparation_heap_bytes(&adapter, input).unwrap();
    assert!(WhisperWindowWorker::prepare_with_bounds(
        &adapter,
        &language,
        input,
        heap_limit - 1,
        MAXIMUM_LAUNCH_MAPPING_BYTES,
        None,
    )
    .is_err());
    assert!(WhisperWindowWorker::prepare_with_bounds(
        &adapter,
        &language,
        input,
        heap_limit,
        MAXIMUM_LAUNCH_MAPPING_BYTES - 1,
        None,
    )
    .is_err());
    assert_eq!(Arc::strong_count(&adapter.discovery), 1);
    use crate::kernel_preparation::image_test_fixture;
    let mut host = crate::StdHost::new();
    host.kernel_resources
        .bind_image_bounds(&image_test_fixture::bounds())
        .unwrap();
    let memory = host.kernel_resources.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let lease_bytes = WhisperWindowWorker::lease_bytes(heap_limit).unwrap();
    let short = host
        .kernel_resources
        .fund_tick_preparation(lease_bytes - 1)
        .unwrap();
    assert!(WhisperWindowWorker::prepare_with_bounds(
        &adapter,
        &language,
        input,
        heap_limit,
        MAXIMUM_LAUNCH_MAPPING_BYTES,
        Some(short),
    )
    .is_err());
    assert_eq!(memory.load(Ordering::Acquire), baseline);
    assert_eq!(Arc::strong_count(&adapter.discovery), 1);
    let lease = host
        .kernel_resources
        .fund_tick_preparation(lease_bytes)
        .unwrap();
    let probe = crate::allocation_probe::begin();
    let worker = WhisperWindowWorker::prepare_with_bounds(
        &adapter,
        &language,
        input,
        heap_limit,
        MAXIMUM_LAUNCH_MAPPING_BYTES,
        Some(lease),
    )
    .unwrap();
    let requested_heap = probe.finish_bytes();
    assert!(
        requested_heap <= heap_limit,
        "{requested_heap} exceeds {heap_limit}"
    );
    assert_eq!(Arc::strong_count(&adapter.discovery), 2);
    let mapping = worker
        .worker
        .as_ref()
        .unwrap()
        .stack_mapping_bytes()
        .unwrap();
    assert!(mapping > LAUNCH_STACK_BYTES as usize);
    assert!(mapping <= MAXIMUM_LAUNCH_MAPPING_BYTES as usize);
    println!(
        "whisper launch requested_heap={requested_heap} heap_limit={heap_limit} stack_mapping={mapping}"
    );
    assert_eq!(memory.load(Ordering::Acquire), baseline + lease_bytes);
    drop(worker);
    assert_eq!(memory.load(Ordering::Acquire), baseline);

    assert_eq!(Arc::strong_count(&adapter.discovery), 1);
    drop(adapter);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn one_window_worker_reuses_its_only_slot_across_two_turns() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
while [ $# -gt 0 ]; do
    if [ "$1" = --output-file ]; then out=$2; shift 2; else shift; fi
done
printf '\n' > "$out.txt"
"#,
    );
    let mut adapter = discover(&executable, &model)
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
        .unwrap();
    let language = crate::hosted_language::tests::request("language/english");
    let clip = conduit_audio::encode_pcm_clip(&[&pcm(&[0, 0])]).unwrap();
    let mut worker = WhisperWindowWorker::prepare(&adapter, &language, clip.len()).unwrap();
    #[cfg(target_os = "linux")]
    {
        let bytes = worker
            .worker
            .as_ref()
            .unwrap()
            .stack_mapping_bytes()
            .unwrap();
        assert!(bytes > LAUNCH_STACK_BYTES as usize);
        assert!(bytes <= MAXIMUM_LAUNCH_MAPPING_BYTES as usize);
    }
    assert!(matches!(
        worker.dispatch(&vec![0; clip.len() + 1]),
        Err(WhisperFailure::AudioOverflow)
    ));
    for _ in 0..2 {
        let probe = crate::allocation_probe::begin();
        let dispatched = worker.dispatch(&clip);
        assert_eq!(probe.finish_bytes(), 0);
        dispatched.unwrap();
        assert!(matches!(
            worker.dispatch(&clip),
            Err(WhisperFailure::ProviderLost)
        ));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut operation = loop {
            let probe = crate::allocation_probe::begin();
            let pending = worker.poll();
            assert_eq!(probe.finish_bytes(), 0);
            if let Some(operation) = pending.unwrap() {
                break operation;
            }
            assert!(
                Instant::now() < deadline,
                "Whisper worker did not return its slot"
            );
            thread::sleep(Duration::from_millis(1));
        };
        let result = adapter
            .wait_for_recognition(&mut operation, || false)
            .unwrap();
        assert!(matches!(
            conduit_tongues::decode_speech_recognition_result(&result).unwrap(),
            conduit_tongues::SpeechRecognitionResult::NoSpeech(_)
        ));
    }
    drop(worker);
    drop(adapter);
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn retiring_an_unpolled_launch_reaps_child_and_allows_next_play() {
    let (root, executable, model) = fixture(
        r#"#!/bin/sh
out=
language=
while [ $# -gt 0 ]; do
case "$1" in
    --output-file) out=$2; shift 2;;
    --language) language=$2; shift 2;;
    *) shift;;
esac
done
[ "$language" = en ] || exit 17
mark="${0%/*}/active-pid"
if [ ! -e "$mark" ]; then
printf '%s\n' "$$" > "$mark"
exec sleep 30
fi
printf 'Pete, status\n' > "$out.txt"
"#,
    );
    let mut adapter = discover(&executable, &model)
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(10)))
        .unwrap();
    let language = crate::hosted_language::tests::request("language/english");
    let clip = conduit_audio::encode_pcm_clip(&[&pcm(&[1, -2, 3, -4])]).unwrap();
    let mut worker = WhisperWindowWorker::prepare(&adapter, &language, clip.len()).unwrap();
    worker.dispatch(&clip).unwrap();

    let marker = root.join("active-pid");
    let deadline = Instant::now() + Duration::from_secs(5);
    let pid = loop {
        if let Ok(text) = std::fs::read_to_string(&marker) {
            if let Ok(pid) = text.trim().parse::<u32>() {
                break pid;
            }
        }
        assert!(Instant::now() < deadline, "fixture provider did not start");
        thread::sleep(Duration::from_millis(1));
    };
    let process = std::path::PathBuf::from(format!("/proc/{pid}"));
    assert!(process.exists());
    assert!(adapter.workspace.join("turn/input.wav").is_file());

    // Leave the launch result in the mailbox, as when the member retires
    // its Play before polling the pending recognition.
    drop(worker);
    assert!(!process.exists(), "retired launch must reap its provider");
    assert!(!adapter.workspace.join("turn").exists());

    let mut next = WhisperWindowWorker::prepare(&adapter, &language, clip.len()).unwrap();
    next.dispatch(&clip).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut operation = loop {
        if let Some(operation) = next.poll().unwrap() {
            break operation;
        }
        assert!(Instant::now() < deadline, "next Play did not launch");
        thread::sleep(Duration::from_millis(1));
    };
    let result = adapter
        .wait_for_recognition(&mut operation, || false)
        .unwrap();
    let result = conduit_tongues::decode_speech_recognition_result(&result).unwrap();
    let event = conduit_tongues::encode_window_event(result)
        .unwrap()
        .unwrap();
    let event = conduit_tongues::decode_recognition_event(&event).unwrap();
    assert_eq!(
        conduit_tongues::committed_user_message(&event)
            .unwrap()
            .unwrap()
            .text,
        "Pete, status"
    );
    assert!(!adapter.workspace.join("turn").exists());
    drop(next);
    drop(adapter);
    std::fs::remove_dir_all(root).unwrap();
}
