//! One acknowledged batch through either explicit speaker or artifact equipment.
use super::super::{AttachedEquipment, Face, MaskShow, RunControl, SpeechFailure, StdHost};
use conduit_std_host::{
    spoken_face_mask::{SpokenBatch, SpokenBatchDelivery},
    spoken_face_stream_execution::{
        execute_spoken_batch_on_attached_artifact_host,
        execute_spoken_batch_on_attached_host_with_capture, SpokenStreamExecutionRefusal,
    },
};
use serde_json::{json, Value};
#[path = "speaker_receipt.rs"]
mod speaker;

pub(in crate::durable_host_control) fn play_batch(
    host: &mut StdHost,
    face: &Face,
    show: &MaskShow,
    batch: &SpokenBatch,
    equipment: Option<&AttachedEquipment>,
    control: &RunControl,
) -> Result<(Value, SpokenBatchDelivery), SpeechFailure> {
    if let Some(equipment) = equipment {
        let result = execute_spoken_batch_on_attached_host_with_capture(
            face,
            show,
            batch,
            &conduit_language::LanguageRequest::new(
                conduit_language::LanguageId::new("language/english".into())
                    .expect("English mechanical Mask Language"),
                None,
                conduit_language::LanguageVarietyPolicy::LanguageSufficient,
            )
            .expect("explicit mechanical Mask request"),
            &equipment.playback,
            &equipment.authorization,
            control,
            host,
        )
        .map_err(speaker::refusal)?;
        speaker::receipt(&result, batch)
    } else {
        let result = execute_spoken_batch_on_attached_artifact_host(
            face,
            show,
            batch,
            &conduit_language::LanguageRequest::new(
                conduit_language::LanguageId::new("language/english".into())
                    .expect("English mechanical Mask Language"),
                None,
                conduit_language::LanguageVarietyPolicy::LanguageSufficient,
            )
            .expect("explicit mechanical Mask request"),
            control,
            host,
        )
        .map_err(|error| {
            if error == SpokenStreamExecutionRefusal::Cancelled {
                SpeechFailure::Cancelled("selected artifact speech cancelled".into())
            } else {
                SpeechFailure::Refused(format!("selected artifact Play refused: {error:?}"))
            }
        })?;
        let artifact_id = result
            .wav_path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| {
                name.len() == 73
                    && name.starts_with("play-")
                    && name.ends_with(".wav")
                    && name[5..69].bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .ok_or_else(|| {
                SpeechFailure::Failed("selected artifact WAV locator is invalid".into())
            })?;
        let bytes = std::fs::read(&result.wav_path)
            .map_err(|error| SpeechFailure::Failed(format!("read completed artifact: {error}")))?;
        use sha2::{Digest, Sha256};
        if bytes.len() as u64 != result.receipt.wav_bytes
            || format!("{:x}", Sha256::digest(&bytes)) != result.receipt.wav_sha256
        {
            return Err(SpeechFailure::Failed(
                "completed artifact changed before its receipt was retained".into(),
            ));
        }
        let pcm = bytes.get(44..).ok_or_else(|| {
            SpeechFailure::Failed("completed artifact omitted its WAV header".into())
        })?;
        let receipt = json!({"output_mode":"wav-artifact", "stream_identity":result.receipt.stream_identity,
            "source_segments_sha256":result.receipt.source_segments_sha256,
            "spoken_segments":batch.segments.iter().map(|segment| segment.segment.text.as_str()).collect::<Vec<_>>(),
            "plan_id":result.receipt.speech_plan_id, "play_id":result.receipt.speech_play_id,
            "provider_sha256":result.receipt.provider_sha256,
            "speaker_blocks_committed":0, "speaker_frames_committed":0,
            "wav_artifact_id":artifact_id, "wav_sha256":result.receipt.wav_sha256,
            "wav_bytes":result.receipt.wav_bytes, "pcm_sha256":format!("{:x}", Sha256::digest(pcm)),
            "pcm_bytes":result.receipt.pcm_bytes, "pcm_blocks":result.receipt.pcm_blocks, "outcome":"completed"});
        Ok((receipt, SpokenBatchDelivery::Completed(result.receipt)))
    }
}
