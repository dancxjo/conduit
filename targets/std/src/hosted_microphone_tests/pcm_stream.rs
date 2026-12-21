//! Synthetic provider exercises finite PCM before subprocess closure.
use super::*;

fn stream_fixture(script: &str, label: &str) -> (PathBuf, AlsaMicrophoneAdapter) {
    let (root, discovery) = parsed_fixture(script, label);
    let selected = discovery.observations[0].clone();
    let adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout: Duration::from_secs(2),
            },
        )
        .unwrap();
    (root, adapter)
}

fn next(capture: &mut FiniteMicrophonePcm) -> Result<MicrophonePcmPoll, MicrophoneFailure> {
    loop {
        match capture.poll(|| false)? {
            MicrophonePcmPoll::Waiting => std::thread::sleep(Duration::from_millis(2)),
            ready => return Ok(ready),
        }
    }
}

#[test]
fn offers_first_block_before_provider_exit_and_preserves_short_block() {
    let _process = microphone_process();
    let (root, mut adapter) = stream_fixture(
        "#!/bin/sh\nprintf 'abcdefghijkl'\nwhile [ ! -f \"$0.go\" ]; do sleep .01; done\nprintf 'mnopqrstuvwxyz012345'\n",
        "stream-before-exit",
    );
    let prepared = adapter.prepare_finite_pcm(17, 6).unwrap();
    let mut stream = adapter.begin_finite_pcm(prepared, || false).unwrap();
    let first_block_allocations = crate::allocation_probe::begin();
    let MicrophonePcmPoll::Ready(first) = next(&mut stream).unwrap() else {
        panic!("first block was unavailable before the provider finished");
    };
    assert_eq!(first.clock_id(), 17);
    assert_eq!(first.start_frame(), 0);
    assert_eq!(stream.pending().unwrap().1, b"abcdefghijkl");
    assert_eq!(
        stream.poll(|| false).unwrap(),
        MicrophonePcmPoll::Ready(first)
    );
    assert!(stream.acknowledge(first));
    assert!(!stream.acknowledge(first));
    assert_eq!(first_block_allocations.finish_bytes(), 0);
    fs::write(root.join("arecord.go"), b"").unwrap();

    let remaining_allocations = crate::allocation_probe::begin();
    let MicrophonePcmPoll::Ready(second) = next(&mut stream).unwrap() else {
        panic!("missing second PCM block");
    };
    assert_eq!(second.start_frame(), 6);
    assert_eq!(stream.pending().unwrap().1, b"mnopqrstuvwx");
    assert!(stream.acknowledge(second));

    let MicrophonePcmPoll::Ready(tail) = next(&mut stream).unwrap() else {
        panic!("missing short final block");
    };
    assert_eq!(tail.start_frame(), 12);
    assert_eq!(tail.frame_count(), 4);
    assert_eq!(stream.pending().unwrap().1, b"yz012345");
    assert!(stream.acknowledge(tail));
    assert_eq!(next(&mut stream).unwrap(), MicrophonePcmPoll::Complete);
    assert!(stream.pending().is_none());
    assert_eq!(remaining_allocations.finish_bytes(), 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn incomplete_sample_provider_loss_and_discontinuity_remain_distinct() {
    let _process = microphone_process();
    for (script, expected) in [
        ("#!/bin/sh\nprintf x\n", MicrophoneFailure::ShortCapture),
        ("#!/bin/sh\nexit 9\n", MicrophoneFailure::ProviderLost),
        (
            "#!/bin/sh\nprintf 'overrun!!!\\n' >&2\nprintf 'abcdefghijkl'\n",
            MicrophoneFailure::CaptureDiscontinuity,
        ),
    ] {
        let (root, mut adapter) = stream_fixture(script, "stream-terminal");
        let prepared = adapter.prepare_finite_pcm(18, 6).unwrap();
        let mut stream = adapter.begin_finite_pcm(prepared, || false).unwrap();
        assert_eq!(next(&mut stream), Err(expected));
        assert_eq!(stream.poll(|| false), Err(expected));
        assert!(stream.pending().is_none());
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn prepared_capture_cannot_move_to_another_provider() {
    let _process = microphone_process();
    let (first_root, first) = stream_fixture(
        "#!/bin/sh\ntouch \"$0.opened\"\nprintf 'first'\n",
        "stream-prepared-provider",
    );
    let (second_root, mut second) = stream_fixture(
        "#!/bin/sh\ntouch \"$0.opened\"\nprintf 'second'\n",
        "stream-unselected-provider",
    );
    let prepared = first.prepare_finite_pcm(19, 6).unwrap();
    assert!(matches!(
        second.begin_finite_pcm(prepared, || false),
        Err(MicrophoneFailure::SelectionDrift)
    ));
    assert!(!first_root.join("arecord.opened").exists());
    assert!(!second_root.join("arecord.opened").exists());
    fs::remove_dir_all(first_root).unwrap();
    fs::remove_dir_all(second_root).unwrap();
}

#[test]
fn every_accepted_window_reuses_the_same_backing_without_resetting_the_byte_limit() {
    let _process = microphone_process();
    for extra in [false, true] {
        let script = if extra {
            "#!/bin/sh\nprintf 'abcdefghijklmnopqrstuvwxyz012345!'\n"
        } else {
            "#!/bin/sh\nprintf 'abcdefghijklmnopqrstuvwxyz012345'\n"
        };
        let (root, mut adapter) = stream_fixture(script, "stream-reuse");
        let prepared = adapter.prepare_finite_pcm(31, 3).unwrap();
        let mut stream = adapter.begin_finite_pcm(prepared, || false).unwrap();
        let expected = b"abcdefghijklmnopqrstuvwxyz012345";
        let mut first = None;
        for offset in (0..30).step_by(6) {
            let MicrophonePcmPoll::Ready(header) = next(&mut stream).unwrap() else {
                panic!("missing block")
            };
            let (_, bytes) = stream.pending().unwrap();
            assert_eq!(bytes, &expected[offset..offset + 6]);
            assert_eq!(header.start_frame(), (offset / 2) as u64);
            assert_eq!(*first.get_or_insert(bytes.as_ptr()), bytes.as_ptr());
            assert!(stream.acknowledge(header));
        }
        if extra {
            assert_eq!(next(&mut stream), Err(MicrophoneFailure::OutputOverflow));
            assert!(stream.pending().is_none());
        } else {
            let MicrophonePcmPoll::Ready(tail) = next(&mut stream).unwrap() else {
                panic!("missing tail")
            };
            assert_eq!(stream.pending().unwrap().1, &expected[30..]);
            assert_eq!(tail.start_frame(), 15);
            assert!(stream.acknowledge(tail));
            assert_eq!(next(&mut stream).unwrap(), MicrophonePcmPoll::Complete);
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn failed_provider_revokes_a_full_window_without_waiting_for_stdout_eof() {
    let _process = microphone_process();
    let (root, mut adapter) = stream_fixture(
        "#!/bin/sh\nprintf 'abcdefghijkl'\nwhile [ ! -f \"$0.go\" ]; do sleep .01; done\nexit 9\n",
        "stream-full-loss",
    );
    let prepared = adapter.prepare_finite_pcm(32, 6).unwrap();
    let mut stream = adapter.begin_finite_pcm(prepared, || false).unwrap();
    let MicrophonePcmPoll::Ready(first) = next(&mut stream).unwrap() else {
        panic!("missing block")
    };
    fs::write(root.join("arecord.go"), b"").unwrap();
    loop {
        match stream.poll(|| false) {
            Ok(MicrophonePcmPoll::Ready(header)) => assert_eq!(header, first),
            Err(MicrophoneFailure::ProviderLost) => break,
            other => panic!("unexpected provider outcome {other:?}"),
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(stream.pending().is_none());
    assert!(!stream.acknowledge(first));
    fs::remove_dir_all(root).unwrap();
}
