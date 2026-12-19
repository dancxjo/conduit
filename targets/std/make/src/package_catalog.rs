//! Build the checked hosted implementation and initialization catalog.
use super::*;

pub(super) fn package_catalog() -> PackageCatalogContribution {
    let mut implementations: BTreeMap<_, _> = conduit_std_offers::supported_nucleus_offers()
        .into_iter()
        .chain(recognition_initialization::capabilities())
        .chain(conduit_std_offers::native_chat_face_offers())
        .chain([conduit_std_offers::seeded_text_flow_offer()])
        .chain([conduit_std_offers::seeded_body_chat_prompt_std_offer()])
        .chain([conduit_std_offers::native_chat_authored_state_offer()])
        .chain([conduit_std_offers::native_chat_submit_offer()])
        .chain([
            conduit_std_offers::body_chat_prompt_std_offer(),
            conduit_std_offers::body_conversation_context_std_offer(),
            conduit_std_offers::committed_turn_to_text_std_offer(),
            conduit_std_offers::flow_merge_text_offer(),
            conduit_std_offers::completed_reply_to_text_std_offer(),
            conduit_std_offers::reply_segment_std_offer(),
            conduit_std_offers::generated_reply_speech_commit_offer(),
            conduit_std_offers::environment_recording_history_offer()
                .expect("shipped original recording Source descriptor"),
            conduit_std_offers::environment_recording_pair_history_offer()
                .expect("shipped paired recording Source descriptor"),
            conduit_std_offers::quantity_observation_face_offer()
                .expect("shipped reported quantity Face descriptor"),
            conduit_std_offers::reported_generation_face_offer()
                .expect("shipped reported generation Face descriptor"),
            conduit_std_offers::reported_generation_pair_face_offer()
                .expect("shipped paired reported generation Face descriptor"),
            conduit_std_offers::body_wake_offer(),
            conduit_std_offers::patchbay_interaction_offer(),
            conduit_std_offers::audio_observed_reply_play_offer(),
            conduit_std_offers::audio_convert_pcm_reply_offer(),
            conduit_std_offers::standing_spoken_show_offer(),
            conduit_std_offers::spoken_segment_forward_offer(),
            conduit_std_offers::playback_receipt_forward_offer(),
            conduit_std_offers::closing_no_interaction_offer(),
            conduit_std_offers::startup_chime_offer(),
            conduit_std_offers::silent_startup_chime_offer(),
            conduit_std_offers::measurement_plot_std_offer(),
            conduit_std_offers::ambient_home_source_offer()
                .expect("shipped Ambient Home observation descriptor"),
            conduit_std_offers::resident_ambient_home_face_offer()
                .expect("shipped Ambient Home Face descriptor"),
            conduit_std_offers::AmbientFaceProjection::Clock
                .offer()
                .expect("shipped ambient clock Face descriptor"),
            conduit_std_offers::AmbientFaceProjection::Wallpaper
                .offer()
                .expect("shipped ambient wallpaper Face descriptor"),
            conduit_std_offers::ambient_clock_source_offer()
                .expect("shipped standalone ambient clock observation descriptor"),
            conduit_std_offers::ambient_wallpaper_source_offer()
                .expect("shipped standalone ambient wallpaper observation descriptor"),
        ])
        .map(|offer| {
            let implementation = offer.implementation.implementation_id.as_str().to_owned();
            let mut prerequisites = offer
                .host_calls
                .iter()
                .map(|requirement| {
                    PrerequisiteNode::HostCall(requirement.contract_id.as_str().to_owned())
                })
                .chain(offer.resource_requirements.iter().map(|requirement| {
                    PrerequisiteNode::Resource(requirement.class_id.as_str().to_owned())
                }))
                .collect::<Vec<_>>();
            if conduit_std_offers::AmbientFaceProjection::for_implementation(&implementation)
                .is_some()
            {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::AMBIENT_HOME_FACE_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_BASE.into(),
                ));
            }
            if implementation
                == conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION
            {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::QUANTITY_OBSERVATION_FACE_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::QUANTITY_OBSERVATION_FACE_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::REPORTED_GENERATION_FACE_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::REPORTED_GENERATION_FACE_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_BASE.into(),
                ));
            }
            if matches!(
                implementation.as_str(),
                conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION
            ) {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::AMBIENT_HOME_SOURCE_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::WHISPER_CLIPS_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base("speech/recognizer".into()));
            }
            prerequisites.sort();
            prerequisites.dedup();
            let mut targets = if matches!(
                implementation.as_str(),
                conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION
                    | conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION
                    | conduit_std_offers::QUANTITY_OBSERVATION_FACE_IMPLEMENTATION
                    | conduit_std_offers::REPORTED_GENERATION_FACE_IMPLEMENTATION
                    | conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_CLOCK_FACE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_WALLPAPER_FACE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_HOME_FACE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION
            ) {
                vec![
                    HOSTED_TARGET_ID.into(),
                    "std/aarch64/raspberry-pi-3-model-b-plus-rev-1.3".into(),
                ]
            } else {
                vec!["std/*/*".into()]
            };
            if matches!(
                implementation.as_str(),
                conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_HOME_FACE_IMPLEMENTATION
            ) {
                targets.extend([
                    HOSTED_MACOS_AARCH64_TARGET_ID.into(),
                    HOSTED_WINDOWS_X86_64_TARGET_ID.into(),
                ]);
            }
            (
                implementation,
                ImplementationMetadata {
                    kind: offer.kind_id.as_str().to_owned(),
                    contract_revision: offer.kind_contract_revision.as_str().to_owned(),
                    targets,
                    prerequisites,
                },
            )
        })
        .collect();
    implementations.extend([
        (
            conduit_body_make::deployment_runtime_catalog::CRECHE_IMPLEMENTATION.into(),
            creche_initialization::metadata(),
        ),
        (
            conduit_std_offers::SOURCE_CHECK_IMPLEMENTATION.into(),
            source_check_initialization::metadata(),
        ),
    ]);
    implementations.extend([
        ollama_initialization::operation_metadata(
            conduit_ai::LLM_GENERATE_FLOW_KIND,
            conduit_ai::LOCAL_MODEL_IMPLEMENTATION,
        ),
        ollama_initialization::operation_metadata(
            conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND,
            conduit_ai::LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION,
        ),
    ]);
    ryan_initialization::with_ryan(microphone_initialization::with_finite_pcm(
        PackageCatalogContribution {
            initialization_contracts: BTreeMap::from([
                ollama_initialization::catalog_entry(),
                (
                    CPU_IMPLEMENTATION.into(),
                    cpu_initialization::cpu_initialization_contract(),
                ),
                (
                    conduit_body_make::deployment_runtime_catalog::CRECHE_IMPLEMENTATION.into(),
                    creche_initialization::creche_encounter_initialization_contract(),
                ),
                (
                    conduit_std_offers::SOURCE_CHECK_IMPLEMENTATION.into(),
                    source_check_initialization::source_check_initialization_contract(),
                ),
                (
                    conduit_std_offers::BODY_STATE_DIRECTORY_DRIVER.into(),
                    directory_initialization::state_contract(),
                ),
                (
                    conduit_std_offers::JSON_SNAPSHOT_DIRECTORY_DRIVER.into(),
                    directory_initialization::json_contract(),
                ),
                (
                    conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION.into(),
                    environment_recording_history_initialization::contract(),
                ),
                (
                    conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION.into(),
                    environment_recording_history_initialization::pair_contract(),
                ),
                (
                    conduit_std_offers::QUANTITY_OBSERVATION_FACE_DRIVER.into(),
                    quantity_initialization::contract(),
                ),
                (
                    conduit_std_offers::REPORTED_GENERATION_FACE_DRIVER.into(),
                    reported_generation_initialization::contract(),
                ),
                (
                    conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_DRIVER.into(),
                    reported_generation_initialization::contract(),
                ),
                (
                    conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION.into(),
                    ambient_initialization::contract(),
                ),
                (
                    conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION.into(),
                    ambient_initialization::contract(),
                ),
                (
                    conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION.into(),
                    ambient_initialization::wallpaper_contract(),
                ),
                (
                    regional_initialization::IMPLEMENTATION.into(),
                    regional_initialization::contract(),
                ),
                (
                    conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION.into(),
                    recognition_initialization::whisper_initialization_contract(),
                ),
                (
                    conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION.into(),
                    playback_initialization::contract(),
                ),
                (
                    conduit_std_offers::MICROPHONE_CLIP_IMPLEMENTATION.into(),
                    alsa_microphone_initialization_contract(),
                ),
                (
                    conduit_std_offers::CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION.into(),
                    alsa_microphone_initialization_contract(),
                ),
            ]),
            implementations,
            dependencies: BTreeMap::from([
                creche_initialization::resource_dependency(),
                source_check_initialization::resource_dependency(),
                (
                    PrerequisiteNode::Resource("conduit.resource/timer-slot@1".into()),
                    vec![PrerequisiteNode::Base("timer/monotonic".into())],
                ),
                (
                    PrerequisiteNode::Base("timer/monotonic".into()),
                    vec![PrerequisiteNode::Driver("hosted/monotonic-clock@1".into())],
                ),
            ]),
            ..Default::default()
        },
    ))
}
