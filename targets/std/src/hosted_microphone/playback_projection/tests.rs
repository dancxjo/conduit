use super::*;
#[path = "../../../tests/common/gallery_expression.rs"]
mod checked;
#[path = "../../../tests/common/window_playback.rs"]
mod window_playback;
use conduit_core::{BootId, HostId, MonotonicClockIdentity, MonotonicInstant, TemporalScale};

fn fixture_clock() -> MonotonicClockIdentity {
    MonotonicClockIdentity::new(
        HostId::from("host/paired-audio"),
        BootId::from("boot/current"),
        "clock/monotonic".into(),
        TemporalScale::Nanoseconds,
        1,
        0,
    )
    .unwrap()
}

fn prepared() -> PreparedPlaybackProjection {
    let mut coefficients = [0; PLAYBACK_FILTER_TAPS];
    coefficients[PLAYBACK_FILTER_TAPS - 1] = 16384;
    PreparedPlaybackProjection::new(
        7,
        8,
        PcmRenderAlignmentBounds {
            acoustic_delay_ns: 4_500_000,
            acoustic_uncertainty_ns: 0,
            maximum_anchor_distance_frames: 600,
            maximum_uncertainty_frames: 2,
        },
        coefficients,
    )
    .unwrap()
}

fn observed(
    stream_clock: u64,
    frame: u64,
    rate: u32,
    instant: &MonotonicInstant,
) -> PcmPositionObservation<'_> {
    PcmPositionObservation {
        stream_clock,
        frame,
        instant,
        sample_rate_hz: rate,
        uncertainty_ns: 0,
    }
}

#[test]
fn projects_only_observed_stereo_into_mono_and_preserves_overlapping_pcm() {
    let clock = fixture_clock();
    let capture_start = MonotonicInstant::new(1_000_000_000, clock.clone()).unwrap();
    let capture = observed(8, 0, CAPTURE_RATE, &capture_start);
    let mut state = prepared();
    let mut evidence = PlaybackEchoEvidence::new(7, 8, 72).unwrap();
    let mut storage = [[0; 2]; 480];
    let mut render = PlaybackRenderReference::new(&mut storage, &clock, 7, 0).unwrap();
    let pcm = [[1250, 1150]; 480];
    let external = core::array::from_fn::<_, 160, _>(|i| i as i16 - 80);
    let raw = external.map(|sample| sample + 600);
    let mut output = [0; 160];

    for block in 0..3 {
        let first = block * 480;
        let end = first + 480;
        let device_time =
            MonotonicInstant::new(1_000_000_000 + (block + 1) * 10_000_000, clock.clone()).unwrap();
        let cursor = observed(7, end, PLAYBACK_RATE, &device_time);
        let capture_frame = 72 + block * 160;
        render.reserve(first, &pcm).unwrap().complete(480).unwrap();
        if block == 0 {
            let window = ObservedPlaybackWindow {
                retained: &render,
                first_frame: first,
                playback: cursor,
                capture,
            };
            assert_eq!(
                state.project(8, capture_frame, &raw, Some(window), &mut output),
                Ok(PlaybackProjectionOutcome::ReferenceRefused(
                    RenderReferenceRefusal::Unobserved
                ))
            );
            assert_eq!(output, raw);
        }
        render.observe_progress(cursor).unwrap();
        let window = ObservedPlaybackWindow {
            retained: &render,
            first_frame: first,
            playback: cursor,
            capture,
        };
        let expected = if block < 2 {
            RecognitionProjectionOutcome::WarmingUp
        } else {
            RecognitionProjectionOutcome::Projected
        };
        assert_eq!(
            state.project_with_echo_evidence(
                capture_frame,
                &raw,
                Some(window),
                &mut output,
                &mut evidence
            ),
            Ok(PlaybackProjectionOutcome::Recognition(expected))
        );
        assert_eq!(output, if block < 2 { raw } else { external });
        render.retire_before(end).unwrap();
    }
    assert_eq!(raw, external.map(|sample| sample + 600));

    let energy = |signal: &[i16]| {
        signal
            .iter()
            .map(|&sample| i64::from(sample).pow(2) as u64)
            .sum::<u64>()
    };
    let before = evidence.summary();
    assert_eq!(before.capture_frames, 480);
    assert_eq!(before.projected_frames, 160);
    assert_eq!(before.raw_energy, 3 * energy(&raw));
    assert_eq!(before.projected_raw_energy, energy(&raw));
    assert_eq!(before.residual_energy, 2 * energy(&raw) + energy(&external));
    assert_eq!(
        state.project_with_echo_evidence(392, &external, None, &mut output, &mut evidence),
        Err(PlaybackProjectionEvidenceRefusal::Evidence(
            PlaybackEchoEvidenceRefusal::DiscontinuousCapture
        ))
    );
    assert_eq!(evidence.summary(), before);
    assert_eq!(
        state.project_with_echo_evidence(552, &external, None, &mut output, &mut evidence),
        Ok(PlaybackProjectionOutcome::Recognition(
            RecognitionProjectionOutcome::MissingReference
        ))
    );
    let after = evidence.summary();
    assert_eq!(after.capture_frames, 640);
    assert_eq!(after.projected_frames, 160);
    assert_eq!(after.raw_energy, before.raw_energy + energy(&external));
    assert_eq!(
        after.residual_energy,
        before.residual_energy + energy(&external)
    );

    use conduit_audio::{
        encode_contiguous_pcm_clip_into, PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation,
    };
    use sha2::{Digest, Sha256};
    let mut bytes: Vec<u8> = raw
        .iter()
        .chain(&raw)
        .chain(&external)
        .chain(&external)
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let encode = |clock, first, bytes: &[u8]| {
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            CAPTURE_RATE,
            PcmChannelLayout::Mono,
            1,
            clock,
            first,
            false,
        )
        .unwrap();
        let mut encoded = vec![0; bytes.len() + 256];
        let len = encode_contiguous_pcm_clip_into(header, bytes, &mut encoded).unwrap();
        encoded.truncate(len);
        encoded
    };
    let clip = encode(8, 72, &bytes);
    let bound = evidence.bind_recognition_clip(&clip).unwrap();
    let result_for = |clip: &[u8]| {
        conduit_tongues::recognized_result(
            Sha256::digest(clip).into(),
            clip.len() as u32,
            "provider/test".into(),
            "What time is it?".into(),
        )
        .unwrap()
    };
    assert_eq!(
        bound.match_recognition_result(&result_for(&clip)).unwrap(),
        after
    );
    let moved = encode(8, 73, &bytes);
    assert!(matches!(
        evidence.bind_recognition_clip(&moved),
        Err(PlaybackEchoEvidenceRefusal::WrongRecognitionWindow)
    ));
    assert!(matches!(
        evidence.bind_recognition_clip(&encode(9, 72, &bytes)),
        Err(PlaybackEchoEvidenceRefusal::WrongRecognitionWindow)
    ));
    bytes[0] ^= 0x01;
    let replacement = encode(8, 72, &bytes);
    assert!(matches!(
        evidence.bind_recognition_clip(&replacement),
        Err(PlaybackEchoEvidenceRefusal::RecognitionPcmMismatch)
    ));
    assert_eq!(
        bound.match_recognition_result(&result_for(&replacement)),
        Err(PlaybackEchoEvidenceRefusal::RecognitionResultMismatch)
    );
}

#[test]
fn refuses_pcm_from_a_different_render_stream_even_with_matching_observation_fields() {
    let clock = fixture_clock();
    let time = MonotonicInstant::new(1_000_000_000, clock.clone()).unwrap();
    let mut state = prepared();
    let mut storage = [[0; 2]; 3];
    let mut unrelated = PlaybackRenderReference::new(&mut storage, &clock, 11, 0).unwrap();
    unrelated
        .reserve(0, &[[123; 2]; 3])
        .unwrap()
        .complete(3)
        .unwrap();
    unrelated
        .observe_progress(observed(11, 3, PLAYBACK_RATE, &time))
        .unwrap();
    let raw = [77];
    let mut output = [0];
    let window = ObservedPlaybackWindow {
        retained: &unrelated,
        first_frame: 0,
        playback: observed(7, 3, PLAYBACK_RATE, &time),
        capture: observed(8, 0, CAPTURE_RATE, &time),
    };
    assert_eq!(
        state.project(8, 71, &raw, Some(window), &mut output),
        Ok(PlaybackProjectionOutcome::ReferenceRefused(
            RenderReferenceRefusal::InvalidStream
        ))
    );
    assert_eq!(output, raw);
}

#[test]
fn refuses_retained_pcm_from_another_boot_even_when_both_new_observations_agree() {
    let current = fixture_clock();
    let old = MonotonicClockIdentity::new(
        current.host_id().clone(),
        BootId::from("boot/old"),
        current.basis_id().into(),
        current.scale(),
        current.resolution_ticks(),
        current.uncertainty_ticks(),
    )
    .unwrap();
    let time = MonotonicInstant::new(1_000_000_000, current.clone()).unwrap();
    let mut storage = [[0; 2]; 3];
    let stale = PlaybackRenderReference::new(&mut storage, &old, 7, 0).unwrap();
    let mut state = prepared();
    let mut output = [0];
    let raw = [77];
    let window = ObservedPlaybackWindow {
        retained: &stale,
        first_frame: 0,
        playback: observed(7, 3, PLAYBACK_RATE, &time),
        capture: observed(8, 0, CAPTURE_RATE, &time),
    };
    assert_eq!(
        state.project(8, 71, &raw, Some(window), &mut output),
        Ok(PlaybackProjectionOutcome::ReferenceRefused(
            RenderReferenceRefusal::WrongClock
        ))
    );
    assert_eq!(output, raw);
}

#[test]
fn echo_correlated_recognition_stays_in_perception_and_independent_words_reach_chat() {
    use conduit_audio::{
        encode_contiguous_pcm_clip_into, PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation,
    };
    use sha2::{Digest, Sha256};

    use crate::spoken_face_mask::{
        available_mask_show, SpokenFaceSession, SpokenRecognitionInteraction,
    };
    let mut chat = conduit_chat::ChatFaceState::new(conduit_chat::ChatFaceConfiguration {
        title: "Body Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Body".into(),
        maximum_history_items: 8,
        maximum_message_bytes: 256,
    })
    .unwrap();
    chat.set_connection(conduit_chat::ChatConnectionState::Connected)
        .unwrap();
    let face = chat.face().unwrap();
    let show = available_mask_show(&face);
    let mut spoken = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();

    let limits = PlaybackEchoTurnLimits {
        minimum_projected_frames: 1_600,
        minimum_projected_power_permille: 950,
        maximum_residual_power_permille: 180,
        minimum_addressing_residual_power_permille: 750,
    };
    let program = checked::expression(window_playback::SOURCE, window_playback::ENTRY);
    let mut evaluator = conduit_plot::PreparedPortableExpressionEvaluator::new(&program).unwrap();
    let mut playback_clear = |bound: &BoundPlaybackEcho, accounted| {
        let input = window_playback::input(&program, bound, accounted);
        let decision = evaluator.evaluate(&input).unwrap();
        assert_eq!(decision, program.evaluate(&input).unwrap());
        decision == [1]
    };
    for (residual, reference, projection, words, expected) in [
        (
            700_i16,
            true,
            RecognitionProjectionOutcome::Projected,
            "My name is Pete Oakesworth.",
            PlaybackEchoTurnDisposition::EchoCorrelated,
        ),
        (
            3_500,
            true,
            RecognitionProjectionOutcome::Projected,
            "Tell me about my notes.",
            PlaybackEchoTurnDisposition::EligibleForAddressing,
        ),
        (
            3_150,
            true,
            RecognitionProjectionOutcome::Projected,
            "My name is Pete Oakesworth.",
            PlaybackEchoTurnDisposition::UnresolvedPlaybackOverlap,
        ),
        (
            4_000,
            true,
            RecognitionProjectionOutcome::UncertainAlignment,
            "My name is Pete Oakesworth.",
            PlaybackEchoTurnDisposition::UnresolvedPlaybackOverlap,
        ),
        (
            4_000,
            false,
            RecognitionProjectionOutcome::MissingReference,
            "Tell me about my notes.",
            PlaybackEchoTurnDisposition::EligibleForAddressing,
        ),
    ] {
        let mut evidence = PlaybackEchoEvidence::new(7, 8, 22).unwrap();
        let outcome = PlaybackProjectionOutcome::Recognition(projection);
        let raw = [4_000; 160];
        let derived = [residual; 160];
        let mut pcm = Vec::new();
        for index in 0..16 {
            evidence
                .check_block(7, 8, 22 + index * 160, raw.len())
                .unwrap();
            evidence.record(&raw, &derived, reference, &outcome);
            pcm.extend(derived.iter().flat_map(|sample| sample.to_le_bytes()));
        }
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            CAPTURE_RATE,
            PcmChannelLayout::Mono,
            1,
            8,
            22,
            false,
        )
        .unwrap();
        let mut clip = vec![0; pcm.len() + 256];
        let length = encode_contiguous_pcm_clip_into(header, &pcm, &mut clip).unwrap();
        let clip = &clip[..length];
        let bound = evidence.bind_recognition_clip(clip).unwrap();
        // Even an addressable interruption must not lend the Body's own
        // speech to a speaker match. Missing coverage also fails closed.
        assert!(!playback_clear(&bound, false));
        assert_eq!(playback_clear(&bound, true), !reference);
        let result = conduit_tongues::recognized_result(
            Sha256::digest(clip).into(),
            length as u32,
            "fixture/provider@1".into(),
            words.into(),
        )
        .unwrap();
        let recognition = conduit_tongues::encode_speech_recognition_result(&result).unwrap();
        let turn = limits.route(&recognition, &bound).unwrap();
        assert_eq!(turn.disposition, expected);
        assert!(std::ptr::eq(turn.recognition, recognition.as_slice()));
        let interaction = spoken
            .route_recognized_interaction(&face, &show, &turn, None, 1)
            .unwrap();
        if expected == PlaybackEchoTurnDisposition::EligibleForAddressing {
            let event =
                conduit_tongues::decode_recognition_event(turn.user_event().unwrap()).unwrap();
            let message = conduit_tongues::committed_user_message(&event)
                .unwrap()
                .unwrap();
            assert_eq!(message.text, words);
            let SpokenRecognitionInteraction::Chat(action) = interaction else {
                panic!("qualified speech did not enter the ordinary chat action")
            };
            assert_eq!(action.message(), &message);
            assert_eq!(
                action.interaction().action_id,
                conduit_chat::CHAT_SEND_ACTION
            );
            assert_eq!(action.interaction().arguments[0].value, words.as_bytes());
        } else {
            assert!(turn.user_event().is_none());
            assert_eq!(interaction, SpokenRecognitionInteraction::PerceptionOnly);
        }
    }
}
