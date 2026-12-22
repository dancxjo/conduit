//! Speaker writes can precede failure. Keep their evidence separate from
//! completed batches and never infer audible words from a partial PCM prefix.
use super::{
    json, SpeechFailure, SpokenBatch, SpokenBatchDelivery, SpokenStreamExecutionRefusal, Value,
};
use conduit_std_host::spoken_face_stream_execution::{
    SpokenPlaybackExecution, SpokenPlaybackOutcome,
};

fn incomplete(cause: SpeechFailure, evidence: Value) -> SpeechFailure {
    SpeechFailure::IncompleteBatch {
        cause: Box::new(cause),
        evidence,
    }
}

pub(super) fn refusal(error: SpokenStreamExecutionRefusal) -> SpeechFailure {
    match error {
        SpokenStreamExecutionRefusal::PlaybackPlay {
            source_show_id,
            source_segments_sha256,
            plan_id,
            selected_resource_pool_id,
            detail,
        } => incomplete(
            SpeechFailure::PlayRefused(detail),
            json!({
                "source_show_id":source_show_id, "source_segments_sha256":source_segments_sha256,
                "plan_id":plan_id, "selected_resource_pool_id":selected_resource_pool_id,
                "outcome":"play-refused-unclassified"
            }),
        ),
        SpokenStreamExecutionRefusal::Cancelled => {
            SpeechFailure::Cancelled("selected speaker Play cancelled".into())
        }
        other => SpeechFailure::Refused(format!("selected speaker Play refused: {other:?}")),
    }
}

fn evidence(result: &SpokenPlaybackExecution) -> Value {
    let metrics = &result.playback.metrics;
    json!({
        "source_show_id":result.source_show_id,
        "stream_identity":result.stream_identity,
        "source_segments_sha256":result.source_segments_sha256,
        "plan_id":result.playback_plan_id, "play_id":result.playback_play_id,
        "provider_sha256":result.provider_sha256,
        "selected_resource_pool_id":result.selected_resource_pool_id,
        "speaker_blocks_committed":metrics.blocks_committed,
        "speaker_frames_committed":metrics.frames_committed,
        "speaker_committed_pcm_sha256":result.playback.committed_pcm_sha256,
        "speaker_underruns":metrics.underruns,
        "speaker_discontinuities":metrics.discontinuities,
        "speaker_first_commit_micros":metrics.first_commit_micros,
        "speaker_maximum_write_micros":metrics.maximum_write_micros,
        "outcome":match result.outcome {
            SpokenPlaybackOutcome::Completed => "completed",
            SpokenPlaybackOutcome::Cancelled => "cancelled",
            SpokenPlaybackOutcome::Failed => "failed",
        }
    })
}

fn completed_capture(
    result: &SpokenPlaybackExecution,
) -> Result<
    (
        &conduit_std_host::spoken_face_stream_execution::SamePlayCapture,
        &str,
    ),
    SpeechFailure,
> {
    match result.outcome {
        SpokenPlaybackOutcome::Cancelled => {
            return Err(SpeechFailure::Cancelled(
                "selected speaker Play cancelled".into(),
            ))
        }
        SpokenPlaybackOutcome::Failed => {
            return Err(SpeechFailure::Failed("selected speaker Play failed".into()))
        }
        SpokenPlaybackOutcome::Completed => {}
    }
    let capture = result.same_play_capture.as_ref().ok_or_else(|| {
        SpeechFailure::Failed("selected speaker Play omitted same-Play WAV capture".into())
    })?;
    // Expose only an exact artifact identity beneath the installation root.
    let artifact_id = capture
        .wav_path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| {
            name.len() == 73
                && name.starts_with("play-")
                && name.ends_with(".wav")
                && name[5..69].bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        .ok_or_else(|| SpeechFailure::Failed("same-Play WAV locator is invalid".into()))?;
    Ok((capture, artifact_id))
}

pub(super) fn receipt(
    result: &SpokenPlaybackExecution,
    batch: &SpokenBatch,
) -> Result<(Value, SpokenBatchDelivery), SpeechFailure> {
    let (capture, artifact_id) =
        completed_capture(result).map_err(|cause| incomplete(cause, evidence(result)))?;
    let mut receipt = evidence(result);
    let spoken_segments: Vec<_> = batch
        .segments
        .iter()
        .map(|segment| segment.segment.text.as_str())
        .collect();
    receipt["spoken_segments"] = json!(spoken_segments);
    receipt["wav_artifact_id"] = json!(artifact_id);
    receipt["wav_sha256"] = json!(capture.wav_sha256);
    receipt["wav_bytes"] = json!(capture.wav_bytes);
    receipt["pcm_sha256"] = json!(capture.pcm_sha256);
    receipt["pcm_bytes"] = json!(capture.pcm_bytes);
    receipt["pcm_blocks"] = json!(capture.pcm_blocks);
    Ok((receipt, result.delivery()))
}

#[cfg(test)]
#[path = "speaker_receipt_tests.rs"]
mod tests;
