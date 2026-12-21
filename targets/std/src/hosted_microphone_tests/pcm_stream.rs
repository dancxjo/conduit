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
