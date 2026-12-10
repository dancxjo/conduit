use super::*;
use conduit_audio::{
    PcmReplyEvent, ReplyPlaybackCompletion, PCM_REPLY_EVENT_PREFIX_BYTES,
    REPLY_PLAYBACK_COMPLETION_BYTES,
};
use conduit_core::{port_id, ConnectionTrack, PortDirection};
use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
use std::collections::BTreeMap;

#[test]
fn funded_speaker_emits_reply_completion_through_the_checked_fore() {
    let (mut host, selected) =
        selected_speaker(conduit_std_offers::audio_observed_reply_play_alsa_offer());
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profiles).unwrap();
    let pcm_bytes = conduit_semantic_catalog::AUDIO_PLAY_REPLY_ALSA_BLOCK_BYTES;
    let document = conduit_plot::parse_syntax_document(&format!(
        "plot observed (
            >> pcm: PcmReplyEvent...| <= {pcm_bytes}B
            completions: ReplyPlaybackCompletion...| <= {REPLY_PLAYBACK_COMPLETION_BYTES}B >>
        ) {{
            speaker: audio/play-observed-pcm-replies
            pcm >> speaker.audio
            speaker.completion >> completions
        }}."
    ));
    let checked = conduit_plot::check_syntax_document(&document, &startup).unwrap();
    let expanded =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "observed", &profiles).unwrap();
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&expanded.expanded, &hosts).unwrap();
    let track = ConnectionTrack::Payload;
    let boundary = BTreeMap::from([
        (
            ForeBoundaryKey {
                direction: PortDirection::Input,
                front_port_id: port_id("pcm"),
                track,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: conduit_semantic_catalog::AUDIO_PLAY_REPLY_ALSA_BLOCK_BYTES,
            },
        ),
        (
            ForeBoundaryKey {
                direction: PortDirection::Output,
                front_port_id: port_id("completions"),
                track,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: REPLY_PLAYBACK_COMPLETION_BYTES as u32,
            },
        ),
    ]);
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &expanded,
        &hosts,
        &choices,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_semantic_catalog::AUDIO_PLAY_REPLY_ALSA_BLOCK_BYTES,
            authority_grants: &[host
                .observed_reply_playback_authority_grant("grant/observed-speaker-test")
                .unwrap()],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundary,
    )
    .unwrap();
    let host_id = &hosts[0].host_id;
    let plan = conduit_planner::seal_exact_plan_with_selected_realizations(
        plan,
        &hosts,
        &[selected
            .observed_reply_realization_advertisement(host_id.clone())
            .unwrap()],
        &[selected.resource_observation(host_id.clone(), "sign/observed-speaker-ready".into())],
    )
    .unwrap();
    let plot = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born_with_plots(
        BodyWorkset::from_plots([plot.clone()]).unwrap(),
        1,
        "observed/born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "observed/wake".into()).unwrap().1;
    let plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    let identity = BodyPlayIdentity::bind(&plan, 1);
    let scope =
        PreparedBodyFragment::prepare_for_host(&wake, &plan, &identity, host.advertisement())
            .unwrap();
    let mut play = host.prepare_funded_remote_fragment(scope).unwrap();
    let mut marker = [0; PCM_REPLY_EVENT_PREFIX_BYTES];
    PcmReplyEvent::Completed { reply: 0 }
        .encode_into(&mut marker)
        .unwrap();
    assert_eq!(
        play.runtime_mut()
            .admit_external_fore("pcm", track, 0, &marker)
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    play.runtime_mut()
        .close_external_fore("pcm", track)
        .unwrap();
    let mut delivered = None;
    assert!((0..32).any(|_| {
        let status = play.step().unwrap();
        if let Some(request) = play.next_host_request() {
            assert!(play
                .runtime_mut()
                .complete_playback_host_call(request)
                .unwrap());
        }
        if let Some(result) = play
            .runtime_mut()
            .take_external_fore("completions", track)
            .unwrap()
        {
            assert!(delivered
                .replace(ReplyPlaybackCompletion::decode(&result.bytes).unwrap())
                .is_none());
        }
        status == SchedulerStatus::Drained
    }));
    assert_eq!(delivered, Some(ReplyPlaybackCompletion::Empty { reply: 0 }));
    let report = play.playback_reports().next().unwrap().1;
    assert_eq!(report.metrics.frames_committed, 0);
    assert_eq!(report.backend, "deterministic-playback-fixture@1");
    host.release_remote_fragment(play).unwrap();
}
