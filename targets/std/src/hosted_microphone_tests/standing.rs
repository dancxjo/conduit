use super::*;

#[test]
fn standing_capture_keeps_one_clock_across_progress_epochs_and_cancels() {
    let _process = microphone_process();
    let (root, discovery) = parsed_fixture(
        r#"#!/usr/bin/python3
import os
import sys
import time

assert "--fatal-errors" in sys.argv and "--samples" not in sys.argv
for _ in range(14):
    os.write(1, bytes(32))
    time.sleep(0.12)
time.sleep(10)
"#,
        "standing-pcm",
    );
    let selected = discovery.observations[0].clone();
    let mut adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout: Duration::from_secs(1),
            },
        )
        .unwrap();
    let started = Instant::now();
    let mut stream = adapter.begin_standing_pcm_stream(81, 16, || false).unwrap();
    for block in 0..14 {
        let header = loop {
            assert!(started.elapsed() < Duration::from_secs(6));
            match stream.poll(false).unwrap() {
                MicrophoneStreamStatus::Waiting => std::thread::sleep(Duration::from_millis(2)),
                MicrophoneStreamStatus::Ready(header) => break header,
                MicrophoneStreamStatus::Complete => panic!("standing capture closed without stop"),
            }
        };
        assert_eq!(header.clock_id(), 81);
        assert_eq!(header.start_frame(), block * 16);
        assert_eq!(header.frame_count(), 16);
        assert!(!header.discontinuity());
        assert!(stream.acknowledge(header));
    }
    assert!(started.elapsed() > Duration::from_secs(1));
    assert_eq!(stream.poll(true), Err(MicrophoneFailure::Cancelled));
    assert_eq!(stream.poll(false), Err(MicrophoneFailure::Cancelled));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn standing_capture_cannot_renew_an_expired_staged_block() {
    let _process = microphone_process();
    let (root, discovery) = parsed_fixture(
        "#!/bin/sh\ndd if=/dev/zero bs=32 count=1 2>/dev/null\nexec sleep 10\n",
        "standing-stalled-admission",
    );
    let selected = discovery.observations[0].clone();
    let timeout = Duration::from_millis(500);
    let mut adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout,
            },
        )
        .unwrap();
    let mut stream = adapter.begin_standing_pcm_stream(83, 16, || false).unwrap();
    let header = loop {
        match stream.poll(false).unwrap() {
            MicrophoneStreamStatus::Waiting => std::thread::sleep(Duration::from_millis(2)),
            MicrophoneStreamStatus::Ready(header) => break header,
            MicrophoneStreamStatus::Complete => panic!("provider unexpectedly closed"),
        }
    };
    std::thread::sleep(timeout);
    assert!(!stream.acknowledge(header));
    assert_eq!(stream.poll(false), Err(MicrophoneFailure::Timeout));
    assert_eq!(stream.write_next(&mut []), Ok(None));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn standing_capture_clean_provider_exit_is_still_provider_loss() {
    let _process = microphone_process();
    let (root, mut adapter) = pcm_stream_fixture("#!/bin/sh\nexit 0\n", "standing-provider-exit");
    let mut stream = adapter.begin_standing_pcm_stream(82, 16, || false).unwrap();
    let started = Instant::now();
    loop {
        assert!(started.elapsed() < Duration::from_secs(4));
        match stream.poll(false) {
            Ok(MicrophoneStreamStatus::Waiting) => std::thread::sleep(Duration::from_millis(2)),
            Err(MicrophoneFailure::ProviderLost) => break,
            other => panic!("unexpected standing capture result: {other:?}"),
        }
    }
    fs::remove_dir_all(root).unwrap();
}
