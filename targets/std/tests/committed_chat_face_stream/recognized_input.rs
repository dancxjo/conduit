//! Bind a controlled ASR result to PCM and submit through the current Chat Show.
use super::*;
use conduit_audio::{
    encode_contiguous_pcm_clip_into, PcmChannelLayout, PcmFrameHeader, PcmRenderAlignmentBounds,
    PcmSampleRepresentation,
};
use conduit_std_host::{
    hosted_microphone::{
        PlaybackEchoEvidence, PlaybackEchoTurnLimits, PreparedPlaybackProjection,
        PLAYBACK_FILTER_TAPS,
    },
    spoken_face_mask::{SpokenFaceSession, SpokenRecognitionInteraction},
};
use sha2::{Digest, Sha256};

pub(super) fn submit_question(
    committed: &conduit_std_host::CommittedForeValue<'_>,
    face: &Face,
    ingress: &BodyLiveForeQueue,
    text: &str,
    sequence: u64,
) -> Result<String, String> {
    let raw = [1_000_i16; 160];
    let mut derived = [0_i16; 160];
    let first_frame = sequence * raw.len() as u64;
    let mut evidence = PlaybackEchoEvidence::new(7, 8, first_frame).unwrap();
    let mut projection = PreparedPlaybackProjection::new(
        7,
        8,
        PcmRenderAlignmentBounds {
            acoustic_delay_ns: 0,
            acoustic_uncertainty_ns: 0,
            maximum_anchor_distance_frames: 1,
            maximum_uncertainty_frames: 0,
        },
        [0; PLAYBACK_FILTER_TAPS],
    )
    .unwrap();
    projection
        .project_with_echo_evidence(first_frame, &raw, None, &mut derived, &mut evidence)
        .unwrap();
    let pcm: Vec<_> = derived
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let header = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        16_000,
        PcmChannelLayout::Mono,
        1,
        8,
        first_frame,
        false,
    )
    .unwrap();
    let mut encoded = [0; 512];
    let extent = encode_contiguous_pcm_clip_into(header, &pcm, &mut encoded).unwrap();
    let clip = &encoded[..extent];
    let bound = evidence.bind_recognition_clip(clip).unwrap();
    let result = conduit_tongues::recognized_result(
        Sha256::digest(clip).into(),
        extent as u32,
        "proof/controlled-recognizer@1".into(),
        text.into(),
    )
    .unwrap();
    let recognition = conduit_tongues::encode_speech_recognition_result(&result).unwrap();
    let turn = PlaybackEchoTurnLimits {
        minimum_projected_frames: 1_600,
        minimum_projected_power_permille: 950,
        maximum_residual_power_permille: 180,
        minimum_addressing_residual_power_permille: 750,
    }
    .route(&recognition, &bound)
    .unwrap();
    let show = face_fixture::available_mask_show(face);
    let mut mask = SpokenFaceSession::new(face.clone(), show.clone())
        .map_err(|why| format!("prepare recognized input: {why:?}"))?;
    let routed = mask
        .route_recognized_interaction(face, &show, &turn, None, sequence)
        .map_err(|why| format!("route recognized input: {why:?}"))?;
    let SpokenRecognitionInteraction::Chat(action) = routed else {
        return Err("controlled recognition did not yield a Chat action".into());
    };
    let unstarted = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
        committed.scope().fragment,
        "human",
        RunControl::default(),
        1,
        1,
    )
    .unwrap();
    assert!(action
        .submit_to_chat_input(committed, &show, &unstarted)
        .is_err());
    assert_eq!(unstarted.status().queue_accepted, 0);
    assert_eq!(
        action.submit_to_chat_input(committed, &show, ingress)?,
        BodyLiveForeAdmission::Accepted { sequence }
    );
    Ok(action.message().turn_identity.clone())
}
