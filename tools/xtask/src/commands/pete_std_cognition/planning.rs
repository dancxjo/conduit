//! Preparation of identity, continuity, and exact ordinary Plot realization.
use super::*;
pub(super) fn context(
    authoring: &conduit_plot::ExpandedAuthoringPlot,
) -> Result<BodyConversationContext, String> {
    let body = Body::born(
        authoring.expanded.source_document_id.clone(),
        authoring.expanded.checked_plot_id.clone(),
        1,
        format!("sign/pete/born/{}", std::process::id()).into(),
    )
    .map_err(|error| format!("birth Pete: {error:?}"))?;
    let (_, wake) = body
        .wake(2, format!("sign/pete/wake/{}", std::process::id()).into())
        .map_err(|error| format!("wake Pete: {error:?}"))?;
    Ok(BodyConversationContext {
        schema: "conduit.body/conversation-context-value@2".into(),
        display_name: "Pete".into(),
        body_id: wake.body_id.clone(),
        wake_id: wake.wake_id.clone(),
        wake_sequence: 2,
        basis: BodyConversationContextBasis {
            body_id: wake.body_id,
            wake_id: wake.wake_id,
            wake_sequence: 2,
            revision: 1,
        },
        hosts: vec![],
        active_plots: vec![authoring.expanded.name.clone()],
        current_plan_id: None,
        active_play_id: None,
        lines: vec![],
        recent_sign_ids: vec![],
    })
}

pub(super) fn checkpoint_context(
    root: &std::path::Path,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
) -> Result<(BodyConversationContext, std::fs::File), String> {
    use std::io::{Read, Write};

    let io_error = |error| format!("Pete checkpoint directory {}: {error}", root.display());
    std::fs::create_dir_all(root).map_err(io_error)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("operator.lock"))
        .map_err(io_error)?;
    lock.try_lock()
        .map_err(|error| format!("lock Pete checkpoint directory {}: {error}", root.display()))?;
    let path = root.join("context.json");
    let context = match std::fs::File::open(&path) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(32_769)
                .read_to_end(&mut bytes)
                .map_err(io_error)?;
            if bytes.len() > 32_768 {
                return Err("Pete checkpoint context exceeds its byte bound".into());
            }
            serde_json::from_slice(&bytes)
                .map_err(|error| format!("decode Pete checkpoint context: {error}"))?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let context = context(authoring)?;
            let candidate = root.join("context.pending");
            let bytes = serde_json::to_vec(&context).map_err(|error| error.to_string())?;
            let mut file = std::fs::File::create(&candidate).map_err(io_error)?;
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(io_error)?;
            std::fs::rename(candidate, path).map_err(io_error)?;
            std::fs::File::open(root)
                .and_then(|directory| directory.sync_all())
                .map_err(io_error)?;
            context
        }
        Err(error) => return Err(io_error(error)),
    };
    Ok((context, lock))
}

pub(super) fn authoring(
    checkpoint: Option<&[u8]>,
) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
    authoring_source(checkpoint, false, false, None)
}
pub(super) fn authoring_cadenced(
    checkpoint: Option<&[u8]>,
) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
    authoring_source(checkpoint, true, false, None)
}
pub(super) fn authoring_cadenced_history(
    checkpoint: &[u8],
) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
    authoring_source(Some(checkpoint), true, true, None)
}

fn authoring_source(
    checkpoint: Option<&[u8]>,
    cadenced: bool,
    history: bool,
    speech_source: Option<&str>,
) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
    authoring_source_with_fixture(checkpoint, cadenced, history, speech_source, None)
}

fn authoring_source_with_fixture(
    checkpoint: Option<&[u8]>,
    cadenced: bool,
    history: bool,
    speech_source: Option<&str>,
    fixture_source: Option<(&str, &str)>,
) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profile = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_flow_state_catalogs(&mut startup, &mut profile)?;
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile)?;
    conduit_chat::install_body_chat_catalog(&mut startup, &mut profile)?;
    conduit_chat::install_episode_loop_catalog(&mut startup, &mut profile)?;
    conduit_pete::install_pete_cognition_catalog(&mut startup, &mut profile)?;
    if let Some(checkpoint) = checkpoint {
        if history {
            conduit_chat::install_episode_history_memory_catalog(
                checkpoint,
                &mut startup,
                &mut profile,
            )?;
        } else {
            conduit_chat::install_episode_resumable_memory_catalog(
                checkpoint,
                &mut startup,
                &mut profile,
            )?;
        }
    }
    if cadenced {
        let (value, trigger) = cadence_contracts()?;
        conduit_semantic_catalog::install_flow_coalesce_finite_kind(
            &value,
            &mut startup,
            &mut profile,
        )?;
        conduit_semantic_catalog::install_current_sample_finite_kind(
            &value,
            &trigger,
            &mut startup,
            &mut profile,
        )?;
    }
    let (source, entry) = match (cadenced, checkpoint.is_some(), history) {
        (false, _, true) => (
            include_str!("../../../../../plots/pete-cognition-cadenced/addressed-history.conduit"),
            "pete-cognition-resumable",
        ),
        (true, _, true) => (
            include_str!("../../../../../plots/pete-cognition-cadenced/history.conduit"),
            "pete-cognition",
        ),
        (true, false, false) => (
            include_str!("../../../../../plots/pete-cognition-cadenced/main.conduit"),
            "pete-cognition",
        ),
        (true, true, false) => (
            include_str!("../../../../../plots/pete-cognition-cadenced/resumable.conduit"),
            "pete-cognition",
        ),
        (false, false, false) => (SOURCE, "pete-cognition"),
        (false, true, false) => (RESUMABLE_SOURCE, "pete-cognition-resumable"),
    };
    #[cfg(test)]
    if fixture_source.is_some() {
        whisper_reply_fixture::install(&mut startup, &mut profile)?;
        conduit_semantic_catalog::install_microphone_clip_catalogs(&mut startup, &mut profile)?;
    }
    let (source, entry) = fixture_source.unwrap_or((source, entry));
    let spoken;
    let (source, entry) = if let Some(speech_source) = speech_source {
        conduit_tongues::install_speech_synthesis_catalog(&mut startup, &mut profile)?;
        conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profile)?;
        conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profile)?;
        spoken = [source, speech_source].join("\n");
        (
            spoken.as_str(),
            fixture_source.map_or("pete-spoken-history", |(_, entry)| entry),
        )
    } else {
        (source, entry)
    };
    let syntax = conduit_plot::parse_syntax_document(source);
    let checked = conduit_plot::check_syntax_document(&syntax, &startup)
        .map_err(|error| format!("check Pete Plot: {error:?}"))?;
    conduit_plot::expand_canonical_plot_for_authoring(&checked, entry, &profile)
        .map_err(|error| format!("expand Pete Plot: {error:?}"))
}

pub(super) fn plan(
    host: &StdHost,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
    resumable: bool,
) -> Result<PlanFragment, String> {
    plan_with_mode(host.advertisement(), authoring, resumable, false, &[], None)
}
pub(super) fn plan_cadenced(
    host: &mut StdHost,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
    resumable: bool,
) -> Result<PlanFragment, String> {
    prepare_cadenced(host, authoring)?;
    plan_with_mode(host.advertisement(), authoring, resumable, true, &[], None)
}

fn prepare_cadenced(
    host: &mut StdHost,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
) -> Result<(), String> {
    let (value, trigger) = cadence_contracts()?;
    host.install_finite_current_sampling(&value, &trigger)?;
    prepare_expressions(host, authoring)
}

fn prepare_expressions(
    host: &mut StdHost,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
) -> Result<(), String> {
    for gear in &authoring.expanded.gears {
        let install = match gear.kind_contract_revision.as_str() {
            conduit_plot::PURE_FILTER_REVISION => StdHost::install_pure_filter,
            conduit_plot::PURE_EXPRESSION_REVISION => StdHost::install_pure_expression,
            _ => continue,
        };
        let conduit_core::ConfigurationValue::Text(encoded) = &gear
            .configuration
            .iter()
            .find(|entry| entry.key == "program")
            .ok_or("missing checked expression program")?
            .value
        else {
            return Err("invalid checked expression program".into());
        };
        let program = conduit_plot::PortableExpressionProgram::from_canonical_hex(encoded)
            .map_err(|error| format!("decode checked expression: {error:?}"))?;
        install(host, &program, gear.inputs[0].temporal)?;
    }
    Ok(())
}
fn cadence_contracts() -> Result<
    (
        conduit_core::CheckedValueContract,
        conduit_core::CheckedValueContract,
    ),
    String,
> {
    let value = conduit_core::CheckedValueContract::new(
        conduit_chat::episode_experience_type()
            .profile()
            .map_err(|e| format!("experience profile: {e:?}"))?
            .value_kind()
            .clone(),
        conduit_chat::MAXIMUM_EPISODE_EXPERIENCE_BYTES as u32,
        vec![],
    )
    .map_err(|e| format!("experience envelope: {e:?}"))?;
    let trigger =
        conduit_core::CheckedValueContract::new(conduit_core::kind_id("value/u64"), 8, vec![])
            .map_err(|e| format!("trigger envelope: {e:?}"))?;
    Ok((value, trigger))
}
fn plan_with_mode(
    advertisement: &conduit_core::HostAdvertisement,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
    resumable: bool,
    cadenced: bool,
    authority_grants: &[conduit_core::AuthorityGrant],
    speaker: Option<&conduit_std_host::hosted_audio::HostedPlaybackSelection>,
) -> Result<PlanFragment, String> {
    let hosts = [advertisement.clone()];
    let placements = default_expanded_placements(&authoring.expanded, &hosts)
        .map_err(|error| format!("place Pete Plot: {error:?}"))?;
    let mut plan = plan_with_speech_routes(
        &hosts,
        &placements,
        authoring,
        resumable,
        cadenced,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 16_384,
            authority_grants,
            protected_resource_grants: &[],
            line_offers: &[],
        },
    )?;
    if let Some(speaker) = speaker {
        let host_id = &advertisement.host_id;
        let reply_playback = authoring
            .expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == "audio/play-pcm-replies");
        let realization = if reply_playback {
            speaker.reply_realization_advertisement(host_id.clone())
        } else {
            speaker.continuous_realization_advertisement(host_id.clone())
        }
        .ok_or("selected speaker does not offer continuous playback")?;
        let observation = speaker.resource_observation(
            host_id.clone(),
            conduit_core::SignId::from("sign/pete-test-speaker-ready"),
        );
        plan = conduit_planner::seal_exact_plan_with_selected_realizations(
            plan,
            &hosts,
            &[realization],
            &[observation],
        )
        .map_err(|error| format!("seal Pete speaker realization: {error:?}"))?;
    }
    if plan.fragments.len() != 1 {
        return Err("Pete cognition requires one local fragment".into());
    }
    plan.fragments
        .pop()
        .ok_or_else(|| "Pete Plan lost its fragment".into())
}

fn plan_with_speech_routes(
    hosts: &[conduit_core::HostAdvertisement],
    placements: &conduit_planner::PlacementChoices,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
    resumable: bool,
    cadenced: bool,
    bases: &[BaseImplementationId],
    options: PlanningOptions<'_>,
) -> Result<conduit_core::Plan, String> {
    let history = authoring
        .expanded
        .gears
        .iter()
        .any(|gear| gear.kind_id.as_str() == conduit_chat::EPISODE_HISTORY_MEMORY_KIND);
    let checkpoint_bound = if history {
        conduit_chat::episode_history_checkpoint::MAXIMUM_HISTORY_BYTES
    } else {
        conduit_chat::MAXIMUM_EPISODE_CHECKPOINT_BYTES
    };
    let clip_input = authoring.expanded.gears.iter().any(|gear| {
        gear.kind_id.as_str() == conduit_tongues::SPEECH_RECOGNIZE_COMMITTED_CLIPS_KIND
    });
    let endpoint_input = authoring
        .expanded
        .gears
        .iter()
        .any(|gear| gear.kind_id.as_str() == conduit_tongues::SPEECH_ENDPOINT_KIND);
    let standing_input = authoring.expanded.gears.iter().any(|gear| {
        gear.kind_id.as_str() == conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND
    });
    let (input_port, input_bytes) = if endpoint_input {
        ("pcm", conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES)
    } else if clip_input {
        ("clips", conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32)
    } else {
        (
            "frames",
            conduit_pete::MAXIMUM_PETE_COGNITION_FRAME_BYTES as u32,
        )
    };
    let boundaries = [
        ("context", PortDirection::Input, 32_768),
        (input_port, PortDirection::Input, input_bytes),
        ("episodes", PortDirection::Output, 32_768),
    ]
    .into_iter()
    .filter(|(name, _, _)| !standing_input || *name != input_port)
    .chain(standing_input.then_some(("request", PortDirection::Input, 16)))
    .chain(cadenced.then_some(("reflections", PortDirection::Input, 8)))
    .chain(cadenced.then_some((
        "reactions",
        PortDirection::Output,
        conduit_chat::MAXIMUM_EPISODE_EXPERIENCE_BYTES as u32,
    )))
    .chain(cadenced.then_some((
        "attention",
        PortDirection::Output,
        conduit_chat::MAXIMUM_EPISODE_EXPERIENCE_BYTES as u32,
    )))
    .chain(resumable.then_some((
        "checkpoints",
        PortDirection::Output,
        checkpoint_bound as u32,
    )))
    .map(|(name, direction, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let offer = |gear: &conduit_core::GearId| {
        let choice = placements.by_gear.get(gear).expect("selected Gear");
        hosts
            .iter()
            .find(|host| host.host_id == choice.host_id)
            .unwrap()
            .capabilities
            .iter()
            .find(|cap| cap.capability_id == choice.capability_id)
            .unwrap()
    };
    let connection_limits = authoring
        .expanded
        .connections
        .iter()
        .map(|cord| {
            let source = authoring
                .expanded
                .gears
                .iter()
                .find(|gear| gear.gear_id == cord.source_gear_id)
                .unwrap();
            let crosses_host = placements.by_gear[&cord.source_gear_id].host_id
                != placements.by_gear[&cord.sink_gear_id].host_id;
            let maximum =
                if crosses_host && source.kind_id.as_str() == "speech/synthesize-reply-events" {
                    conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES
                } else if source.kind_id.as_str()
                    == conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND
                {
                    conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES
                } else if source.kind_id.as_str() == conduit_tongues::SPEECH_ENDPOINT_KIND {
                    conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32
                } else if matches!(
                    source.kind_id.as_str(),
                    conduit_chat::EPISODE_RETRIEVAL_PRODUCER_KIND
                        | conduit_chat::EPISODE_HISTORY_RETRIEVAL_PRODUCER_KIND
                ) {
                    match cord.source_port_id.as_str() {
                        "capture" => conduit_chat::MAXIMUM_EPISODE_RETRIEVAL_CAPTURE_BYTES as u32,
                        "window" => conduit_ai::TEMPORAL_EVIDENCE_FLOW_MAX_BYTES as u32,
                        _ => 16384,
                    }
                } else {
                    16384
                };
            (
                (
                    cord.source_gear_id.clone(),
                    cord.source_port_id.clone(),
                    cord.sink_gear_id.clone(),
                    cord.sink_port_id.clone(),
                ),
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: maximum
                        .min(offer(&cord.source_gear_id).limits.max_queue_bytes)
                        .min(offer(&cord.sink_gear_id).limits.max_queue_bytes),
                },
            )
        })
        .collect();
    plan_expanded_authoring_with_connection_limits(
        authoring,
        hosts,
        placements,
        bases,
        options,
        &connection_limits,
        &boundaries,
    )
    .map_err(|error| format!("plan Pete Plot: {error:?}"))
}

#[cfg(test)]
fn checked_spoken_history(seed: &[u8]) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
    checked_spoken_plot(seed, false)
}

#[cfg(test)]
fn checked_spoken_plot(
    seed: &[u8],
    reply_events: bool,
) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
    let source = [
        include_str!("../../../../../plots/pete-cognition-cadenced/committed-reply.conduit"),
        if reply_events {
            include_str!(
                "../../../../../plots/pete-cognition-cadenced/spoken-addressed-replies.conduit"
            )
        } else {
            include_str!("../../../../../plots/pete-cognition-cadenced/spoken-history.conduit")
        },
    ]
    .join("\n");
    authoring_source(Some(seed), !reply_events, true, Some(&source))
}

#[cfg(test)]
#[test]
fn cadenced_spoken_history_has_one_checked_episode_to_playback_chain() {
    let seed =
        conduit_chat::episode_history_checkpoint::upgrade(&conduit_chat::initial_episode_memory())
            .unwrap();
    let authoring = checked_spoken_history(&seed).unwrap();
    let plot = authoring.expanded;
    assert_eq!(plot.name, "pete-spoken-history");
    for kind in [
        "body/episode-history-memory-resume",
        "body/episode-history-retrieval-window",
        "body/episode-history-retrieval-context",
        "speech/commit-generated-replies",
        "speech/synthesize-stream",
        "audio/convert-pcm-flow",
        "audio/continuous-play",
    ] {
        assert_eq!(
            plot.gears
                .iter()
                .filter(|gear| gear.kind_id.as_str() == kind)
                .count(),
            1,
            "{kind}"
        );
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires an explicitly supplied reviewed Ryan voice fixture"]
fn spoken_pete_plan_selects_ryan_and_the_fixture_speaker_without_starting() {
    spoken_fixture_setup::exercise(false, false, false, false);
}

#[cfg(all(test, feature = "pete-playback-fixture"))]
#[test]
#[ignore = "requires a reviewed Ryan voice and local pinned Gemma on the fixture host"]
fn spoken_pete_drains_a_real_model_reply_to_the_deterministic_sink() {
    spoken_fixture_setup::exercise(true, false, false, false);
}

#[cfg(all(test, feature = "pete-playback-fixture"))]
#[test]
#[ignore = "requires reviewed Whisper, Gemma, and Ryan assets on the fixture Host"]
fn one_play_runs_reviewed_whisper_gemma_and_ryan() {
    spoken_fixture_setup::exercise(true, true, false, false);
}

#[cfg(all(test, feature = "pete-playback-fixture"))]
#[test]
#[ignore = "requires reviewed recorded PCM, Whisper, Gemma, and Ryan"]
fn one_play_endpoints_pcm_before_whisper_gemma_and_ryan() {
    spoken_fixture_setup::exercise(true, true, true, false);
}

#[cfg(all(test, feature = "pete-playback-fixture"))]
#[test]
#[ignore = "requires admitted fixture Whisper, Gemma and Ryan assets"]
fn two_hosts_plan_pete_pcm_return() {
    spoken_fixture_setup::exercise(true, true, true, true);
}

#[cfg(all(test, feature = "pete-playback-fixture"))]
#[path = "split_speech_fixture.rs"]
mod split_speech_fixture;

#[cfg(test)]
#[path = "spoken_fixture_setup.rs"]
mod spoken_fixture_setup;

#[cfg(all(test, feature = "pete-playback-fixture"))]
#[path = "spoken_execution_fixture.rs"]
mod spoken_execution_fixture;

#[cfg(test)]
fn checked_whisper_reply_fixture(
    seed: &[u8],
) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
    checked_whisper_fixture(seed, false, false)
}

#[cfg(test)]
fn checked_whisper_fixture(
    seed: &[u8],
    stream_pcm: bool,
    standing: bool,
) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
    let speech = include_str!(
        "../../../../../plots/pete-cognition-cadenced/whisper-addressed-fixture.conduit"
    );
    let source;
    let (fixture, entry) = if stream_pcm {
        source = [
            speech,
            include_str!(
                "../../../../../plots/pete-cognition-cadenced/whisper-pcm-fixture.conduit"
            ),
            if standing {
                include_str!(
                    "../../../../../plots/pete-cognition-cadenced/whisper-standing-fixture.conduit"
                )
            } else {
                ""
            },
        ]
        .join("\n");
        let name = if standing {
            "pete-whisper-standing-fixture"
        } else {
            "pete-whisper-pcm-fixture"
        };
        (source.as_str(), name)
    } else {
        (speech, "pete-whisper-addressed-fixture")
    };
    authoring_source_with_fixture(
        Some(seed),
        false,
        true,
        Some(include_str!(
            "../../../../../plots/pete-cognition-cadenced/committed-reply.conduit"
        )),
        Some((fixture, entry)),
    )
}

#[cfg(test)]
#[path = "whisper_reply_fixture.rs"]
mod whisper_reply_fixture;
