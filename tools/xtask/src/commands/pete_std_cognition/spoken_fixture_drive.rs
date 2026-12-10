//! Bounded scheduler drive shared by the spoken cognition fixtures.
use super::*;

pub(super) fn settle_with_generation_mode(
    host: &mut StdHost,
    play: &mut AdmittedRemoteFragment,
    episodes: &mut Vec<conduit_chat::EpisodeRecord>,
    background: bool,
    mut observe: impl FnMut(&AdmittedRemoteFragment),
) -> (SchedulerStatus, bool) {
    let mut whisper_dispatched = false;
    for _ in 0..12_000 {
        let mut transferred = background && host.poll_fixture_background_generation(play).unwrap();
        if let Some(request) = play.next_host_request() {
            let began_whisper = host
                .begin_fixture_committed_clip_call(play, request)
                .unwrap();
            whisper_dispatched |= began_whisper;
            let handled = began_whisper
                || (background
                    && host
                        .begin_fixture_background_generation(play, request)
                        .unwrap())
                || play.complete_portable_host_call(request).unwrap()
                || (play.playback_reports().next().is_some()
                    && play.complete_fixture_audio_host_call(request).unwrap())
                || host
                    .complete_remote_voice_host_call(play, request, || false)
                    .unwrap();
            assert!(
                handled,
                "unhandled fixture Host Call {}",
                play.host_request_view(request)
                    .unwrap()
                    .contract_id
                    .as_str()
            );
            transferred = true;
        }
        observe(play);
        for port in ["episodes", "checkpoints"] {
            while let Some(value) = play
                .take_external_fore(port, ConnectionTrack::Payload)
                .unwrap()
            {
                if port == "episodes" {
                    episodes.push(conduit_chat::EpisodeRecord::decode(&value.bytes).unwrap());
                }
                transferred = true;
            }
        }
        let status = play.step().unwrap_or_else(|error| {
            let failed = play
                .kernel_signs()
                .events()
                .filter(|event| event.kind == conduit_kernel::KernelEventKind::BackFailed)
                .last();
            let placement = failed.and_then(|event| {
                play.kernel_identity()
                    .placements
                    .iter()
                    .find(|(node, _)| *node == event.node)
            });
            panic!(
                "fixture Play {} failed at {placement:?}, Sign {failed:?}: {error}",
                play.identity().active_play_id.as_str()
            );
        });
        if !transferred && !matches!(status, SchedulerStatus::Progress { .. }) {
            return (status, whisper_dispatched);
        }
    }
    panic!("Pete fixture exceeded its bounded step count");
}
