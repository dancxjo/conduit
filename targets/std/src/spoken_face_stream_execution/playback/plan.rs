//! Seal the ordinary spoken stream against its selected playback resources.
use super::*;
use conduit_core::{CapabilityId, GearId, PlanFragment, SignId};
use conduit_planner::PlacementChoice;

pub(super) struct SelectedPlaybackPlan {
    pub(super) fragment: PlanFragment,
    pub(super) source_document_id: String,
    pub(super) checked_plot_id: String,
}

pub(super) fn prepare_selected_playback_plan(
    language: &conduit_language::LanguageRequest,
    config: &StdHostConfig,
    selection: &HostedPlaybackSelection,
    authorization: &ExplicitPlaybackAuthorization,
    host: &StdHost,
    capture: bool,
) -> Result<SelectedPlaybackPlan, SpokenStreamExecutionRefusal> {
    let mut startup = StartupCatalog::new();
    startup
        .insert_value_kind_alias(
            "SpeakableText",
            kind_id(conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND),
        )
        .map_err(SpokenStreamExecutionRefusal::Check)?;
    let mut profiles = ProfileCatalog::new();
    conduit_tongues::install_speech_synthesis_catalog(&mut startup, &mut profiles)
        .map_err(SpokenStreamExecutionRefusal::Check)?;
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profiles)
        .map_err(SpokenStreamExecutionRefusal::Check)?;
    let checked = check_syntax_document(
        &parse_syntax_document(&if capture {
            spoken_playback_with_capture_plot(language)
        } else {
            spoken_playback_plot(language)
        }),
        &startup,
    )
    .map_err(|error| SpokenStreamExecutionRefusal::Check(format!("{error:?}")))?;
    let authoring =
        expand_canonical_plot_for_authoring(&checked, "spoken_face_playback", &profiles)
            .map_err(|error| SpokenStreamExecutionRefusal::Check(format!("{error:?}")))?;

    let hosts = [host.advertisement().clone()];
    let mut placements = conduit_planner::default_expanded_placements(&authoring.expanded, &hosts)
        .map_err(|error| SpokenStreamExecutionRefusal::Plan(format!("{error:?}")))?;
    let speaker = authoring
        .expanded
        .gears
        .iter()
        .find(|gear| gear.gear_id == GearId::from("spoken_face_playback/speaker"))
        .ok_or_else(|| SpokenStreamExecutionRefusal::Plan("Plot omitted speaker gear".into()))?;
    placements.by_gear.insert(
        speaker.gear_id.clone(),
        PlacementChoice {
            host_id: config.host_id.clone(),
            capability_id: CapabilityId::from("audio-play-alsa-hw"),
        },
    );
    if capture {
        if !host.wav_artifact.as_ref().is_some_and(|artifact| {
            artifact.boot_id == config.boot_id
                && artifact.offer_generation == config.offer_generation
                && artifact.is_unpublished()
        }) {
            return Err(SpokenStreamExecutionRefusal::Plan(
                "selected retained WAV artifact capacity is unavailable".into(),
            ));
        }
        let artifact = authoring
            .expanded
            .gears
            .iter()
            .find(|gear| gear.gear_id == GearId::from("spoken_face_playback/artifact"))
            .ok_or_else(|| {
                SpokenStreamExecutionRefusal::Plan("Plot omitted artifact gear".into())
            })?;
        placements.by_gear.insert(
            artifact.gear_id.clone(),
            PlacementChoice {
                host_id: config.host_id.clone(),
                capability_id: CapabilityId::from("audio-write-wav-artifact"),
            },
        );
    }
    let mut grants = vec![host
        .playback_authority_grant(authorization.grant_id())
        .map_err(SpokenStreamExecutionRefusal::Plan)?];
    if host.speech_synthesis.is_some() {
        grants.push(
            host.streaming_speech_authority_grant()
                .map_err(SpokenStreamExecutionRefusal::Plan)?,
        );
    }
    if capture {
        grants.push(
            host.wav_artifact_authority_grant("grant/spoken-face-same-play-wav")
                .map_err(SpokenStreamExecutionRefusal::Plan)?,
        );
    }
    let boundary = BTreeMap::from([(
        conduit_planner::ForeBoundaryKey {
            direction: conduit_core::PortDirection::Input,
            front_port_id: conduit_core::port_id("segments"),
            track: conduit_core::ConnectionTrack::Payload,
        },
        conduit_planner::ConnectionQueueLimits {
            item_capacity: 1,
            byte_capacity: 2048,
        },
    )]);
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authoring,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 2048,
            authority_grants: &grants,
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundary,
    )
    .map_err(|error| SpokenStreamExecutionRefusal::Plan(format!("{error:?}")))?;
    if !plan.realization_backs.is_empty() {
        return Err(SpokenStreamExecutionRefusal::Plan(
            "selected playback sealing cannot discard Plot back provenance".into(),
        ));
    }
    let selected_pool = selection.pool_id();
    let plan = conduit_planner::seal_exact_plan_with_selected_realizations(
        plan,
        &hosts,
        &[selection.realization_advertisement(config.host_id.clone())],
        &[selection.resource_observation(
            config.host_id.clone(),
            SignId::from("sign/spoken-face-playback-resource-ready"),
        )],
    )
    .map_err(|error| SpokenStreamExecutionRefusal::Plan(format!("{error:?}")))?;
    let [fragment] = plan.fragments.as_slice() else {
        return Err(SpokenStreamExecutionRefusal::Plan(
            "spoken playback Plan was not one local fragment".into(),
        ));
    };
    let speaker = fragment
        .placements
        .iter()
        .find(|placement| placement.gear_id == GearId::from("spoken_face_playback/speaker"))
        .ok_or_else(|| SpokenStreamExecutionRefusal::Plan("Plan omitted audio/play".into()))?;
    if speaker.implementation_id.as_str() != conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
        || speaker.resources.len() != 1
        || speaker.resources[0].pool_id != selected_pool
        || speaker.authority.len() != 1
        || speaker.authority[0].grant_id.as_str() != authorization.grant_id()
    {
        return Err(SpokenStreamExecutionRefusal::Plan(
            "Plan did not bind the selected speaker resource and grant".into(),
        ));
    }
    if capture {
        let artifact = fragment
            .placements
            .iter()
            .find(|placement| placement.gear_id == GearId::from("spoken_face_playback/artifact"))
            .ok_or_else(|| {
                SpokenStreamExecutionRefusal::Plan("Plan omitted WAV artifact".into())
            })?;
        if artifact.implementation_id.as_str()
            != conduit_std_offers::AUDIO_WAV_ARTIFACT_IMPLEMENTATION
            || artifact.resources.len() != 1
            || artifact.resources[0].pool_id.as_str() != "std/audio/wav-artifact"
            || artifact.authority.len() != 1
            || artifact.authority[0].grant_id.as_str() != "grant/spoken-face-same-play-wav"
        {
            return Err(SpokenStreamExecutionRefusal::Plan(
                "Plan did not bind the selected artifact resource and grant".into(),
            ));
        }
    }
    Ok(SelectedPlaybackPlan {
        fragment: fragment.clone(),
        source_document_id: checked.source_document_id.as_str().into(),
        checked_plot_id: authoring.expanded.checked_plot_id.as_str().into(),
    })
}
