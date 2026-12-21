use super::*;
use conduit_std_host::hosted_audio::{PlaybackLifecycle, PlaybackMetrics, PlaybackReport};

fn interrupted(outcome: SpokenPlaybackOutcome) -> SpokenPlaybackExecution {
    SpokenPlaybackExecution {
        outcome,
        face_id: "face".into(),
        face_revision: 4,
        source_show_id: "show".into(),
        stream_identity: "stream".into(),
        source_segments_sha256: "segments".into(),
        provider_sha256: "provider".into(),
        host_id: "host".into(),
        boot_id: "boot".into(),
        offer_generation: conduit_core::OfferGeneration(1),
        selected_resource_pool_id: "pool".into(),
        authority_grant_id: "grant".into(),
        source_document_id: "source".into(),
        checked_plot_id: "plot".into(),
        playback_plan_id: "plan".into(),
        playback_play_id: "play".into(),
        same_play_capture: None,
        playback: PlaybackReport {
            backend: "fixture",
            resource_pool_id: "pool".into(),
            alsa_target: "private-device".into(),
            lifecycle: PlaybackLifecycle::Underrun,
            committed_pcm_sha256: "prefix".into(),
            timing_class: "fixture",
            clock_correlation: "fixture",
            controlled_staging_bytes: 1024,
            external_buffer_class: "fixture",
            metrics: PlaybackMetrics {
                blocks_committed: 2,
                frames_committed: 480,
                discontinuities: 0,
                underruns: 1,
                first_commit_micros: Some(12),
                minimum_write_micros: Some(7),
                maximum_write_micros: Some(23),
                total_write_micros: 30,
                period_frames: 240,
                buffer_frames: 960,
            },
        },
    }
}

#[test]
fn partial_speaker_effect_survives_an_earlier_completed_batch() {
    for (outcome, label) in [
        (SpokenPlaybackOutcome::Failed, "failed"),
        (SpokenPlaybackOutcome::Cancelled, "cancelled"),
    ] {
        let result = interrupted(outcome);
        let batch = SpokenBatch {
            face_id: "face".into(),
            face_revision: 4,
            source_show_id: "show".into(),
            stream_identity: "stream".into(),
            source_segments_sha256: "segments".into(),
            segments: vec![],
        };
        let cause = receipt(&result, &batch).err().unwrap();
        let failure = SpeechFailure::Partial {
            cause: Box::new(cause),
            completed_batches: vec![json!({"play_id":"prior"})],
        };
        assert_eq!(failure.outcome(), label);
        assert_eq!(failure.completed_batches(), &[json!({"play_id":"prior"})]);
        let effect = failure.incomplete_batch().unwrap();
        assert_eq!(effect["outcome"], label);
        assert_eq!(effect["play_id"], "play");
        assert_eq!(effect["speaker_frames_committed"], 480);
        assert_eq!(effect["speaker_committed_pcm_sha256"], "prefix");
        assert_eq!(effect["speaker_underruns"], 1);
        assert_eq!(effect["speaker_first_commit_micros"], 12);
        assert!(!effect.to_string().contains("private-device"));
        assert!(effect.get("spoken_segments").is_none());
        assert!(effect.get("wav_artifact_id").is_none());
    }
}

#[test]
fn unclassified_refusal_has_no_invented_play_or_write_counts() {
    let failure = refusal(SpokenStreamExecutionRefusal::PlaybackPlay {
        source_show_id: "show".into(),
        source_segments_sha256: "segments".into(),
        plan_id: "plan".into(),
        selected_resource_pool_id: "pool".into(),
        detail: "provider unavailable".into(),
    });
    assert_eq!(failure.outcome(), "play-refused-unclassified");
    let effect = failure.incomplete_batch().unwrap();
    assert_eq!(effect["plan_id"], "plan");
    assert!(effect.get("play_id").is_none());
    assert!(effect.get("speaker_frames_committed").is_none());
    assert!(failure.completed_batches().is_empty());
    assert_eq!(
        refusal(SpokenStreamExecutionRefusal::Cancelled).outcome(),
        "cancelled"
    );
}
