use super::*;
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};

#[test]
fn queued_window_holds_exact_bytes_and_does_not_consume_a_pressured_carrier() {
    let mut endpoint = QueuedEnergyEndpoint::new(40).unwrap();
    for frame in 0..65 {
        let samples = [if frame < 25 { 16 } else { 0 }; ENDPOINT_FRAME_BYTES];
        assert_eq!(
            endpoint.push(&pcm(7, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &samples)),
            Ok(EndpointAdmission::Accepted)
        );
    }
    let pending = endpoint.pending().unwrap();
    assert_eq!((pending.clock, pending.start_frame), (7, 0));
    let expected = pending.pcm.to_vec();
    let mut clip_bytes = vec![0; conduit_audio::MAXIMUM_PCM_CLIP_BYTES];
    assert_eq!(
        pending.encode_clip_into(&mut clip_bytes[..1]),
        Err(conduit_audio::PcmClipError::BoundExceeded)
    );
    let extent = pending.encode_clip_into(&mut clip_bytes).unwrap();
    let clip = conduit_audio::PcmClipView::decode(&clip_bytes[..extent]).unwrap();
    assert_eq!(clip.frame_count() as usize * 2, expected.len());
    let first = clip.frames().next().unwrap().header;
    assert_eq!((first.clock_id(), first.start_frame()), (7, 0));
    assert!(clip
        .frames()
        .flat_map(|frame| frame.payload)
        .copied()
        .eq(expected.iter().copied()));
    let next = pcm(
        7,
        (65 * ENDPOINT_FRAME_SAMPLES) as u64,
        &[16; ENDPOINT_FRAME_BYTES],
    );
    assert_eq!(endpoint.push(&next), Ok(EndpointAdmission::Full));
    assert!(!endpoint.acknowledge(8, 0));
    assert_eq!(endpoint.pending().unwrap().pcm, expected);
    assert!(endpoint.acknowledge(7, 0));
    assert_eq!(endpoint.push(&next), Ok(EndpointAdmission::Accepted));
    endpoint.reset();
    assert!(endpoint.pending().is_none());
}

#[test]
fn selected_silence_bound_keeps_a_short_pause_and_closes_at_four_hundred_ms() {
    let mut endpoint = EnergyEndpoint::with_trailing_frames(40).unwrap();
    let mut windows = Vec::new();
    for frame in 0..110 {
        let speech = (0..25).contains(&frame) || (45..70).contains(&frame);
        let samples = [if speech { 16 } else { 0 }; ENDPOINT_FRAME_BYTES];
        endpoint
            .push(
                &pcm(1, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &samples),
                |start, bytes, reason| {
                    windows.push((frame, start, bytes.len(), reason));
                },
            )
            .unwrap();
    }
    assert_eq!(
        windows,
        [(
            109,
            0,
            110 * ENDPOINT_FRAME_BYTES,
            EnergyEndpointReason::Silence
        )]
    );
    assert!(EnergyEndpoint::with_trailing_frames(0).is_none());
}

#[test]
fn longer_pause_splits_at_short_bound_but_remains_one_turn_at_six_hundred_ms() {
    for (trailing, expected) in [(40, &[104, 224][..]), (60, &[244][..])] {
        let mut endpoint = EnergyEndpoint::with_trailing_frames(trailing).unwrap();
        let mut closes = Vec::new();
        for frame in 0..245 {
            let speech = frame < 65 || (120..185).contains(&frame);
            let samples = [if speech { 16 } else { 0 }; ENDPOINT_FRAME_BYTES];
            endpoint
                .push(
                    &pcm(1, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &samples),
                    |_, _, _| closes.push(frame),
                )
                .unwrap();
        }
        assert_eq!(closes, expected);
    }
}

#[test]
fn sustained_speech_splits_at_the_clip_limit_and_reset_discards_partial_turn() {
    let mut endpoint = EnergyEndpoint::default();
    let mut captured = 0;
    let frame = [16; ENDPOINT_FRAME_BYTES];
    for index in 0..(MAXIMUM_FRAMES * 2 + MINIMUM_SPEECH) {
        let start = (index * ENDPOINT_FRAME_SAMPLES) as u64;
        let carrier = pcm(1, start, &frame);
        endpoint
            .push(&carrier, |first, pcm, reason| {
                assert_eq!(
                    first,
                    (captured * MAXIMUM_FRAMES * ENDPOINT_FRAME_SAMPLES) as u64
                );
                assert_eq!(pcm.len(), MAXIMUM_FRAMES * ENDPOINT_FRAME_BYTES);
                assert_eq!(reason, EnergyEndpointReason::MaximumDuration);
                captured += 1;
            })
            .unwrap();
    }
    assert_eq!(captured, 2);
    endpoint.reset();
    for index in 0..END_SILENCE {
        let start = (index * ENDPOINT_FRAME_SAMPLES) as u64;
        let carrier = pcm(2, start, &[0; ENDPOINT_FRAME_BYTES]);
        endpoint
            .push(&carrier, |_, _, _| panic!("discarded speech was committed"))
            .unwrap();
    }
}

#[test]
fn quiet_input_between_two_turns_keeps_both_capture_positions() {
    let mut endpoint = EnergyEndpoint::default();
    let initial_quiet = PRE_ROLL * 2;
    let interturn_quiet = END_SILENCE + PRE_ROLL;
    let second_onset = initial_quiet + MINIMUM_SPEECH + interturn_quiet;
    let speech_ranges = [
        initial_quiet..initial_quiet + MINIMUM_SPEECH,
        second_onset..second_onset + MINIMUM_SPEECH,
    ];
    let mut windows = Vec::new();
    for frame in 0..second_onset + MINIMUM_SPEECH + END_SILENCE {
        let active = speech_ranges.iter().any(|range| range.contains(&frame));
        let payload = [if active { 16 } else { 0 }; ENDPOINT_FRAME_BYTES];
        let carrier = pcm(5, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &payload);
        endpoint
            .push(&carrier, |start, samples, reason| {
                assert_eq!(reason, EnergyEndpointReason::Silence);
                windows.push((start, samples.len()));
            })
            .unwrap();
    }
    let window_bytes = (PRE_ROLL + MINIMUM_SPEECH + END_SILENCE) * ENDPOINT_FRAME_BYTES;
    assert_eq!(
        windows,
        [
            (
                ((initial_quiet - PRE_ROLL) * ENDPOINT_FRAME_SAMPLES) as u64,
                window_bytes
            ),
            (
                ((second_onset - PRE_ROLL) * ENDPOINT_FRAME_SAMPLES) as u64,
                window_bytes
            ),
        ]
    );
}

#[test]
fn endpoint_windows_survive_uneven_carriers_across_turn_boundaries() {
    let starts = [20, 113];
    let frames = 190 * ENDPOINT_FRAME_SAMPLES;
    let samples = (0..frames)
        .flat_map(|sample| {
            let frame = sample / ENDPOINT_FRAME_SAMPLES;
            let active = starts
                .iter()
                .any(|start| (*start..*start + 30).contains(&frame));
            let value = if active {
                4100 + (sample % 521) as i16
            } else {
                0
            };
            value.to_le_bytes()
        })
        .collect::<Vec<_>>();

    let windows = |carrier_frames: usize| {
        let mut endpoint = QueuedEnergyEndpoint::new(40).unwrap();
        let mut output = Vec::new();
        for (index, payload) in samples.chunks(carrier_frames * 2).enumerate() {
            let input = pcm(7, (index * carrier_frames) as u64, payload);
            assert_eq!(endpoint.push(&input), Ok(EndpointAdmission::Accepted));
            if let Some(clip) = endpoint.pending() {
                let (clock, start) = (clip.clock, clip.start_frame);
                output.push((clock, start, clip.reason, clip.pcm.to_vec()));
                assert!(endpoint.acknowledge(clock, start));
            }
        }
        output
    };

    let aligned = windows(ENDPOINT_FRAME_SAMPLES);
    assert_eq!(aligned.len(), 2);
    assert_eq!(windows(2047), aligned);
    assert_eq!(windows(333), aligned);
}

#[test]
fn quiet_leading_sound_survives_late_threshold_crossing() {
    let mut endpoint = EnergyEndpoint::default();
    let backing_capacity = endpoint.allocation_capacity();
    let onset = 60;
    let quiet_attack = onset - 30;
    let frame = [1; ENDPOINT_FRAME_BYTES];
    let mut emitted = 0;
    for index in 0..onset + MINIMUM_SPEECH + END_SILENCE {
        let samples = if index == quiet_attack {
            frame
        } else if (onset..onset + MINIMUM_SPEECH).contains(&index) {
            [16; ENDPOINT_FRAME_BYTES]
        } else {
            [0; ENDPOINT_FRAME_BYTES]
        };
        let carrier = pcm(9, (index * ENDPOINT_FRAME_SAMPLES) as u64, &samples);
        endpoint
            .push(&carrier, |first, samples, reason| {
                assert_eq!(reason, EnergyEndpointReason::Silence);
                let first = first as usize / ENDPOINT_FRAME_SAMPLES;
                assert!(first <= quiet_attack, "quiet attack was discarded");
                let offset = (quiet_attack - first) * ENDPOINT_FRAME_BYTES;
                assert_eq!(&samples[offset..offset + ENDPOINT_FRAME_BYTES], &frame);
                emitted += 1;
            })
            .unwrap();
    }
    assert_eq!(emitted, 1);
    assert_eq!(endpoint.allocation_capacity(), backing_capacity);
}

fn pcm(clock: u64, start: u64, frame: &[u8]) -> Vec<u8> {
    PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        16_000,
        PcmChannelLayout::Mono,
        u16::try_from(frame.len() / 2).unwrap(),
        clock,
        start,
        false,
    )
    .unwrap()
    .encode_frame(frame)
    .unwrap()
}

#[test]
fn intermittent_quiet_speech_keeps_exact_samples_and_rejects_incomplete_onsets() {
    use conduit_core::{ConfigurationEntry, ConfigurationValue};
    let field = |name: &str, value| ConfigurationEntry {
        key: name.into(),
        value: ConfigurationValue::U64(value),
    };
    let threshold = field("minimum-rms-millionths", 4500);
    let onset = field("onset-window-frames", 5);
    assert!(
        crate::EndpointSettings::from_configuration(&[threshold.clone(), threshold.clone()])
            .is_none()
    );
    assert!(crate::EndpointSettings::from_configuration(&[field("unknown", 5)]).is_none());
    let settings = crate::EndpointSettings::from_configuration(&[onset, threshold]).unwrap();
    let mut endpoint = QueuedEnergyEndpoint::configured(settings);
    let mut expected = Vec::new();
    for frame in 0..99 {
        let level: i16 = if frame < 60 && frame % 2 == 0 {
            180
        } else {
            100
        };
        let samples: Vec<_> = [level, -level]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect::<Vec<_>>()
            .repeat(ENDPOINT_FRAME_SAMPLES / 2);
        expected.extend_from_slice(&samples);
        assert_eq!(
            endpoint.push(&pcm(7, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &samples)),
            Ok(EndpointAdmission::Accepted)
        );
        if frame < 98 {
            assert!(endpoint.pending().is_none());
        }
    }
    let clip = endpoint.pending().unwrap();
    assert_eq!((clip.clock, clip.start_frame), (7, 0));
    assert_eq!(clip.pcm, expected);
    endpoint.reset();
    // Two qualifying frames per five cannot open a clip, even over a long run.
    for frame in 0..160 {
        let samples = [if frame < 100 && frame % 5 < 2 { 16 } else { 0 }; ENDPOINT_FRAME_BYTES];
        endpoint
            .push(&pcm(8, (frame * ENDPOINT_FRAME_SAMPLES) as u64, &samples))
            .unwrap();
        assert!(endpoint.pending().is_none());
    }
}
