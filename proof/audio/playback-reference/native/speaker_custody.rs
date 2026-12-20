//! Fenced silent USB fixture for direct ALSA accepted writes and device status.

use conduit_audio::{
    check_pcm_position_cadence, PcmChannelLayout, PcmFrameHeader, PcmPositionCadence,
    PcmPositionObservation, PcmSampleRepresentation, PCM_FRAME_HEADER_ENCODED_LEN,
};
use conduit_core::{
    BootId, HostId, MonotonicClockIdentity, MonotonicInstant, OfferGeneration, TemporalScale,
};
use conduit_std_host::hosted_audio::{
    NativeAlsaDrain, NativeAlsaEndpointIdentity, NativeAlsaRead, NativeAlsaRefusal,
    NativeAlsaWrite, NativePcmInput, NativePcmInputProgress, NativePcmInputRefusal,
    PlaybackRenderReference, PreparedNativeAlsaCapture, PreparedNativeAlsaLibrary,
    PreparedNativeAlsaPlayback, RenderReferenceRefusal, SOURCE_CLOCK_ID,
};
use conduit_std_host::hosted_microphone::AlsaMicrophoneFormat;
use std::path::Path;
use std::time::{Duration, Instant};

const SAMPLE_RATE_HZ: u32 = 48_000;
const BLOCK: usize = 240;
const SUBMIT: u64 = 38_400;

fn parse_digest(value: &str) -> [u8; 32] {
    assert_eq!(value.len(), 64);
    std::array::from_fn(|index| u8::from_str_radix(&value[2 * index..2 * index + 2], 16).unwrap())
}

fn position(
    stream: u64,
    rate: u32,
    frame: u64,
    instant: &MonotonicInstant,
) -> PcmPositionObservation<'_> {
    PcmPositionObservation {
        stream_clock: stream,
        frame,
        instant,
        sample_rate_hz: rate,
        uncertainty_ns: 0,
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let duplex = match args.next().as_deref() {
        Some("--authorize-silent-usb") => false,
        Some("--authorize-silent-usb-duplex") => true,
        _ => panic!("explicit physical audio fixture authority is required"),
    };
    let library_path = args.next().unwrap();
    let hash = parse_digest(&args.next().unwrap());
    let playback_discovery_hash = parse_digest(&args.next().unwrap());
    let capture_discovery_hash = args.next().unwrap();
    let other_library = args
        .next()
        .map(|path| (path, parse_digest(&args.next().unwrap())));
    assert!(args.next().is_none());
    let clock = MonotonicClockIdentity::new(
        HostId::from("motherbrain/quiet-fixture"),
        BootId::from("motherbrain/quiet-fixture-boot"),
        "clock/monotonic".into(),
        TemporalScale::Nanoseconds,
        1,
        0,
    )
    .unwrap();
    let endpoint = NativeAlsaEndpointIdentity {
        card_id: "Device",
        device: 0,
        base_identity: "2-1:1.0",
    };
    assert!(matches!(
        PreparedNativeAlsaLibrary::prepare(Path::new(&library_path), [0; 32]),
        Err(NativeAlsaRefusal::LibraryIdentityMismatch),
    ));
    let library = PreparedNativeAlsaLibrary::prepare(Path::new(&library_path), hash).unwrap();
    if let Some((path, digest)) = other_library {
        // A different, verified system library cannot inherit ALSA symbols
        // through reuse of the live library's /proc/self/fd loader pathname.
        assert!(matches!(
            PreparedNativeAlsaLibrary::prepare(Path::new(&path), digest),
            Err(NativeAlsaRefusal::MissingSymbol)
        ));
    }
    let prepare_speaker = |identity, digest| {
        PreparedNativeAlsaPlayback::prepare(
            identity,
            clock.boot_id().clone(),
            OfferGeneration(1),
            digest,
            &library,
        )
    };
    assert!(matches!(
        prepare_speaker(endpoint, [0; 32]),
        Err(NativeAlsaRefusal::DiscoveryIdentityMismatch),
    ));
    assert!(matches!(
        prepare_speaker(
            NativeAlsaEndpointIdentity {
                base_identity: "absent",
                ..endpoint
            },
            playback_discovery_hash
        ),
        Err(NativeAlsaRefusal::StaleSelection),
    ));
    let prepared = prepare_speaker(endpoint, playback_discovery_hash).unwrap();
    let capture_prepared = duplex.then(|| {
        let prepare_capture = |identity, digest: &str| {
            PreparedNativeAlsaCapture::prepare(
                identity,
                Path::new("/usr/bin/arecord"),
                digest,
                AlsaMicrophoneFormat::AlsaPlug,
                &library,
            )
        };
        assert!(matches!(
            prepare_capture(endpoint, &"0".repeat(64)),
            Err(NativeAlsaRefusal::DiscoveryIdentityMismatch),
        ));
        prepare_capture(endpoint, &capture_discovery_hash).unwrap()
    });
    // Endpoint preparations each retain the exact verified library.
    drop(library);
    let mut capture = capture_prepared.as_ref().map(|prepared| {
        let mut capture = prepared.open_selected().unwrap();
        assert_eq!(capture.poll_position().unwrap(), None);
        assert_eq!(
            capture.poll_read(&mut [0_i16; 1]),
            Err(NativeAlsaRefusal::InvalidLifecycle)
        );
        capture.start().unwrap();
        assert_eq!(capture.start(), Err(NativeAlsaRefusal::InvalidLifecycle));
        capture
    });
    let mut speaker = prepared.open_selected().unwrap();
    // The fixture's bounded working memory is preallocated before any write.
    let mut storage = [[0; 2]; 32_768];
    let mut input = NativePcmInput::new();
    let mut ready_for_block = true;
    let mut pcm_pending = 0;
    let mut pcm_partial = 0;
    let mut reference = PlaybackRenderReference::new(&mut storage, &clock, 7, 0).unwrap();
    let silence = [[0; 2]; BLOCK];
    let mut checked = [[7; 2]; BLOCK];
    let mut accepted = 0_u64;
    let mut released = 0_u64;
    let mut repeated = 0;
    let mut stale_timestamp_positions = 0;
    let mut discontinuities = 0;
    let mut first_moving = None;
    let mut previous: Option<(u64, MonotonicInstant)> = None;
    let mut capture_previous: Option<(u64, MonotonicInstant)> = None;
    let mut captured_frames = 0_u64;
    let mut capture_position = 0_u64;
    let mut rejected_capture_positions = 0;
    let mut raw_capture = [0_i16; 160];
    let deadline = Instant::now() + Duration::from_secs(3);

    while accepted < SUBMIT
        || released < 24_000
        || (duplex && (captured_frames < 6000 || capture_position < 6000))
    {
        assert!(
            Instant::now() < deadline,
            "bounded USB fixture exceeded deadline: capture={captured_frames}, qualified={capture_position}"
        );
        if accepted < SUBMIT {
            if ready_for_block {
                if accepted != 0 {
                    let stale = encoded_silence(7_000 + accepted - BLOCK as u64);
                    assert_eq!(
                        input.accept_block(&stale),
                        Err(NativePcmInputRefusal::DiscontinuousInput)
                    );
                }
                let encoded = encoded_silence(7_000 + accepted);
                assert_eq!(
                    input.accept_block(&encoded[..PCM_FRAME_HEADER_ENCODED_LEN]),
                    Err(NativePcmInputRefusal::InvalidPcm),
                );
                input.accept_block(&encoded).unwrap();
                assert_eq!(
                    input.accept_block(&encoded),
                    Err(NativePcmInputRefusal::Busy)
                );
                ready_for_block = false;
            }
            match input.poll(&mut speaker, &mut reference).unwrap() {
                NativePcmInputProgress::Pending => pcm_pending += 1,
                NativePcmInputProgress::Accepted {
                    frames,
                    block_complete,
                } => {
                    accepted += frames as u64;
                    pcm_partial += usize::from(!block_complete);
                    ready_for_block = block_complete;
                }
            }
        }
        let candidate = if released < 24_000 || accepted < SUBMIT {
            speaker.poll_position().unwrap()
        } else {
            None
        };
        if let Some(candidate) = candidate {
            let frame = candidate.device_frame;
            let stamp = candidate.monotonic_ns;
            let instant = MonotonicInstant::new(stamp, clock.clone()).unwrap();
            let mut fresh = true;
            if let Some((last_frame, last_instant)) = &previous {
                if last_instant.ticks() == stamp {
                    fresh = false;
                    if *last_frame == frame {
                        repeated += 1;
                    } else {
                        // Some USB status calls update delay against a held
                        // timestamp. Their new pointer has no fresh time anchor.
                        stale_timestamp_positions += 1;
                    }
                } else {
                    match check_pcm_position_cadence(
                        position(7, SAMPLE_RATE_HZ, *last_frame, last_instant),
                        position(7, SAMPLE_RATE_HZ, frame, &instant),
                        250_000,
                    ) {
                        Ok(PcmPositionCadence::Advanced) => {
                            first_moving.get_or_insert(frame);
                            reference
                                .observe_progress(position(7, SAMPLE_RATE_HZ, frame, &instant))
                                .unwrap();
                            while released < frame {
                                let count = (frame - released).min(BLOCK as u64) as usize;
                                reference
                                    .copy_observed(released, &mut checked[..count])
                                    .unwrap();
                                assert_eq!(checked[..count], silence[..count]);
                                released += count as u64;
                                reference.retire_before(released).unwrap();
                            }
                        }
                        Ok(PcmPositionCadence::Repeated) => repeated += 1,
                        Err(_) => discontinuities += 1,
                    }
                }
            }
            if fresh {
                previous = Some((frame, instant));
            }
        }
        if let Some(capture) = capture.as_mut() {
            if let NativeAlsaRead::Captured {
                first_frame,
                frames,
            } = capture.poll_read(&mut raw_capture).unwrap()
            {
                assert_eq!(first_frame, captured_frames);
                assert!(frames <= raw_capture.len());
                captured_frames += frames as u64;
            }
            if let Some(candidate) = capture.poll_position().unwrap() {
                let frame = candidate.device_frame;
                let instant = MonotonicInstant::new(candidate.monotonic_ns, clock.clone()).unwrap();
                if let Some((previous_frame, previous_time)) = &capture_previous {
                    if frame != *previous_frame && instant.ticks() != previous_time.ticks() {
                        let cadence = check_pcm_position_cadence(
                            position(8, 16_000, *previous_frame, previous_time),
                            position(8, 16_000, frame, &instant),
                            250_000,
                        );
                        if cadence == Ok(PcmPositionCadence::Advanced) {
                            capture_position = frame;
                        } else {
                            rejected_capture_positions += 1;
                            if rejected_capture_positions <= 8 {
                                eprintln!(
                                    "capture cursor={frame} previous={previous_frame} elapsed_ns={} {cadence:?}",
                                    i128::from(instant.ticks()) - i128::from(previous_time.ticks()),
                                );
                            }
                        }
                        capture_previous = Some((frame, instant));
                    }
                } else {
                    capture_previous = Some((frame, instant));
                }
            }
        }
        std::thread::sleep(Duration::from_micros(400));
    }
    assert!(released < accepted);
    assert!(ready_for_block);
    assert!(pcm_pending > 0);
    assert_eq!(
        input.poll(&mut speaker, &mut reference),
        Err(NativePcmInputRefusal::Idle)
    );
    assert_eq!(
        reference.copy_observed(released, &mut checked[..1]),
        Err(RenderReferenceRefusal::Unobserved)
    );
    reference.mark_lost();
    assert_eq!(
        reference.copy_observed(released, &mut checked[..1]),
        Err(RenderReferenceRefusal::Lost)
    );
    let drain_started = Instant::now();
    let mut drain_polls = 0;
    let mut microphone_frames_during_drain = 0;
    while speaker.poll_drain().unwrap() == NativeAlsaDrain::Pending {
        assert!(drain_started.elapsed() < Duration::from_secs(2));
        assert_eq!(speaker.poll_position().unwrap(), None);
        assert_eq!(
            speaker.poll_write(&silence),
            Err(NativeAlsaRefusal::InvalidLifecycle)
        );
        if let Some(capture) = capture.as_mut() {
            if let NativeAlsaRead::Captured {
                first_frame,
                frames,
            } = capture.poll_read(&mut raw_capture).unwrap()
            {
                assert_eq!(
                    first_frame,
                    captured_frames + microphone_frames_during_drain
                );
                microphone_frames_during_drain += frames as u64;
            }
        }
        drain_polls += 1;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(drain_polls > 0);
    assert_eq!(
        speaker.poll_drain().unwrap(),
        NativeAlsaDrain::Drained {
            accepted_frames: accepted
        }
    );
    if duplex {
        assert!(microphone_frames_during_drain > 0);
    }
    drop(speaker);
    drop(capture);
    prove_short_drain_and_underrun(&prepared, &silence);

    println!(
        "{{\"accepted_frames\":{accepted},\"observed_frames\":{released},\"first_qualified_cursor\":{},\"duplicate_statuses\":{repeated},\"stale_timestamp_positions\":{stale_timestamp_positions},\"phase_discontinuities\":{discontinuities},\"captured_frames\":{captured_frames},\"qualified_capture_cursor\":{capture_position},\"pcm_pending\":{pcm_pending},\"pcm_partial\":{pcm_partial},\"drain_polls\":{drain_polls},\"microphone_frames_during_drain\":{microphone_frames_during_drain},\"raw_audio_retained\":false}}",
        first_moving.unwrap()
    );
}

fn prove_short_drain_and_underrun(
    prepared: &PreparedNativeAlsaPlayback,
    silence: &[[i16; 2]; BLOCK],
) {
    let mut speaker = prepared.open_selected().unwrap();
    for _ in 0..20 {
        assert_eq!(
            speaker.poll_write(silence).unwrap(),
            NativeAlsaWrite::Accepted(BLOCK)
        );
    }
    // Ten blocks are below the provider's automatic start threshold.
    assert_eq!(speaker.poll_position().unwrap(), None);
    assert_eq!(speaker.poll_drain().unwrap(), NativeAlsaDrain::Pending);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let NativeAlsaDrain::Drained { accepted_frames } = speaker.poll_drain().unwrap() {
            assert_eq!(accepted_frames, 20 * BLOCK as u64);
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(speaker);

    let mut speaker = prepared.open_selected().unwrap();
    for _ in 0..60 {
        assert_eq!(
            speaker.poll_write(silence).unwrap(),
            NativeAlsaWrite::Accepted(BLOCK)
        );
    }
    // Leave the running endpoint unfed for longer than its admitted buffer.
    std::thread::sleep(Duration::from_millis(550));
    for _ in 0..2 {
        assert_eq!(speaker.poll_drain(), Err(NativeAlsaRefusal::Underrun));
    }
}

fn encoded_silence(source_frame: u64) -> [u8; PCM_FRAME_HEADER_ENCODED_LEN + BLOCK * 4] {
    let header = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        SAMPLE_RATE_HZ,
        PcmChannelLayout::StereoLeftRight,
        BLOCK as u16,
        SOURCE_CLOCK_ID,
        source_frame,
        false,
    )
    .unwrap();
    let mut encoded = [0; PCM_FRAME_HEADER_ENCODED_LEN + BLOCK * 4];
    encoded[..PCM_FRAME_HEADER_ENCODED_LEN].copy_from_slice(&header.encode());
    encoded
}
