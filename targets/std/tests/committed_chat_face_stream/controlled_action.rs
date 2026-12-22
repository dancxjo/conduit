use super::host::{
    hosted_microphone::{
        PlaybackEchoEvidence, PlaybackEchoTurnLimits, PreparedPlaybackProjection,
        MAXIMUM_RECOGNITION_PROJECTION_FRAMES as BLOCK, PLAYBACK_FILTER_TAPS,
    },
    spoken_face_mask::{SpokenChatAction, SpokenFaceSession, SpokenRecognitionInteraction},
};
use conduit_audio::{
    encode_contiguous_pcm_clip_into, PcmChannelLayout, PcmFrameHeader, PcmRenderAlignmentBounds,
    PcmSampleRepresentation,
};
use conduit_face::{Face, MaskShow};
use sha2::{Digest, Sha256};

pub(crate) fn controlled_turn(text: &str, sequence: u64) -> PreparedTurn {
    controlled_samples(text, sequence, &[1000; 160])
}

pub(crate) fn controlled_samples(text: &str, sequence: u64, samples: &[i16]) -> PreparedTurn {
    controlled_on_clock(text, sequence, samples, 8)
}

pub(crate) fn controlled_on_clock(
    text: &str,
    sequence: u64,
    samples: &[i16],
    clock: u64,
) -> PreparedTurn {
    prepare_clock(samples, sequence * samples.len() as u64, clock, |clip| {
        let result = conduit_tongues::recognized_result(
            Sha256::digest(clip).into(),
            clip.len() as u32,
            "proof/controlled-recognizer@1".into(),
            text.into(),
        )
        .unwrap();
        conduit_tongues::encode_speech_recognition_result(&result).unwrap()
    })
}

pub(crate) struct PreparedTurn {
    pub(super) evidence: PlaybackEchoEvidence,
    pub(super) clip: Vec<u8>,
    recognition: Vec<u8>,
}

pub(crate) fn prepare(
    raw: &[i16],
    sequence: u64,
    recognize: impl FnOnce(&[u8]) -> Vec<u8>,
) -> PreparedTurn {
    prepare_at(raw, sequence * raw.len() as u64, recognize)
}

pub(crate) fn prepare_at(
    raw: &[i16],
    first_frame: u64,
    recognize: impl FnOnce(&[u8]) -> Vec<u8>,
) -> PreparedTurn {
    prepare_clock(raw, first_frame, 8, recognize)
}
fn prepare_clock(
    raw: &[i16],
    first_frame: u64,
    clock: u64,
    recognize: impl FnOnce(&[u8]) -> Vec<u8>,
) -> PreparedTurn {
    let mut derived = vec![0_i16; raw.len()];
    let mut evidence = PlaybackEchoEvidence::new(7, clock, first_frame).unwrap();
    let mut projection = PreparedPlaybackProjection::new(
        7,
        clock,
        PcmRenderAlignmentBounds {
            acoustic_delay_ns: 0,
            acoustic_uncertainty_ns: 0,
            maximum_anchor_distance_frames: 1,
            maximum_uncertainty_frames: 0,
        },
        [0; PLAYBACK_FILTER_TAPS],
    )
    .unwrap();
    let mut frame = first_frame;
    for (input, output) in raw.chunks(BLOCK).zip(derived.chunks_mut(BLOCK)) {
        projection
            .project_with_echo_evidence(frame, input, None, output, &mut evidence)
            .unwrap();
        frame += input.len() as u64;
    }
    let pcm: Vec<_> = derived
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let header = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        16_000,
        PcmChannelLayout::Mono,
        1,
        clock,
        first_frame,
        false,
    )
    .unwrap();
    let mut encoded = vec![0; conduit_audio::MAXIMUM_PCM_CLIP_BYTES];
    let extent = encode_contiguous_pcm_clip_into(header, &pcm, &mut encoded).unwrap();
    encoded.truncate(extent);
    let recognition = recognize(&encoded);
    PreparedTurn {
        evidence,
        clip: encoded,
        recognition,
    }
}

impl PreparedTurn {
    pub(crate) fn qualified_turn(&self) -> super::host::hosted_microphone::PlaybackEchoTurn<'_> {
        let bound = self.evidence.bind_recognition_clip(&self.clip).unwrap();
        let turn = PlaybackEchoTurnLimits {
            minimum_projected_frames: 1_600,
            minimum_projected_power_permille: 950,
            maximum_residual_power_permille: 180,
            minimum_addressing_residual_power_permille: 750,
        }
        .route(&self.recognition, &bound)
        .unwrap();
        assert_eq!(turn.interval(), bound.interval());
        turn
    }

    pub(crate) fn action(
        &self,
        face: &Face,
        show: &MaskShow,
        sequence: u64,
    ) -> Result<SpokenChatAction, String> {
        self.route(face, show, sequence, None)
    }

    pub(crate) fn route(
        &self,
        face: &Face,
        show: &MaskShow,
        sequence: u64,
        encounter: Option<super::host::spoken_face_mask::SpokenEncounterTurn<'_>>,
    ) -> Result<SpokenChatAction, String> {
        let turn = self.qualified_turn();
        let mut mask = SpokenFaceSession::new(face.clone(), show.clone())
            .map_err(|why| format!("prepare recognized input: {why:?}"))?;
        let routed = match encounter {
            Some(policy) => mask.route_encounter(face, show, &turn, policy, sequence),
            None => mask.route_recognized_interaction(face, show, &turn, None, sequence),
        }
        .map_err(|why| format!("route recognized input: {why:?}"))?;
        match routed {
            SpokenRecognitionInteraction::Chat(action) => Ok(action),
            SpokenRecognitionInteraction::Reading(_) => {
                Err("recognized a Face reading command".into())
            }
            SpokenRecognitionInteraction::PerceptionOnly => Err("no qualified user event".into()),
        }
    }
}
