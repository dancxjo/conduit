//! Catalog assembly for checking the reviewed portable plot inventory.

pub(super) fn catalogs(
) -> Result<(conduit_plot::StartupCatalog, conduit_plot::ProfileCatalog), String> {
    let mut startup = conduit_signal::primary_signal_startup_catalog();
    let mut profile = conduit_signal::primary_signal_profile_catalog();
    conduit_plot::quantity_conversion::install(&mut startup, &mut profile)?;
    conduit_body_make::deployment_runtime_catalog::install_creche_catalogs(
        &mut startup,
        &mut profile,
    )?;
    conduit_body_make::stem_runtime_catalog::install_womb_catalogs(&mut startup, &mut profile)?;
    conduit_body_make::stem_runtime_catalog::install_stem_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_body_startup_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_pitch_tone_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_text_state_catalogs(&mut startup, &mut profile)?;
    conduit_text::install_morse_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_indicator_face_catalog(&mut startup, &mut profile)?;
    conduit_time::install_time_every_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_ambient_display_types(&mut startup)?;
    conduit_semantic_catalog::install_ambient_clock_kind(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_ambient_clock_face_kind(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_ambient_clock_snapshot_face_kind(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_ambient_wallpaper_face_kind(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_resident_wallpaper_kinds(&mut startup, &mut profile)?;
    conduit_time::install_tick_catalog(&mut startup, &mut profile)?;
    conduit_time::install_rhythm_catalog(&mut startup, &mut profile)?;
    conduit_time::install_historical_timeline_catalog(&mut startup, &mut profile)?;
    conduit_time::install_replay_source_catalog(&mut startup, &mut profile)?;
    conduit_time::install_replay_control_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_pulse_face_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_rhythm_face_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_timing_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_count_pipeline_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_flow_state_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_state_toggle_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_signal_garden_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_logic_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_math_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_quantity_mapping_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_quantity_info_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_normalized_quantity_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_layout_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_face_composition_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_graphics_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_graphics_face_catalog(&mut startup, &mut profile)?;
    conduit_face::install_bitmap_face_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_keyboard_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_application_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_ambient_home_observation_kind(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_ambient_home_face_kind(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_quantity_observation_face_kind(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_reported_generation_face_kind(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_environment_recording_history_kind(
        &mut startup,
        &mut profile,
    )?;
    conduit_semantic_catalog::install_input_semantic_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_saved_choice_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_button_indicator_catalogs(&mut startup, &mut profile)?;
    conduit_web::install_http_catalogs(&mut startup, &mut profile)?;
    conduit_thermostat_plot::install_catalogs(&mut startup, &mut profile)?;
    conduit_web::install_json_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_recurrence_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_schedule_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_calendar_provider_catalogs(&mut startup, &mut profile)?;
    conduit_face::install_geometry_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_vision_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_experience_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_experience_evidence_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_purpose_catalogs(&mut startup, &mut profile)?;
    conduit_language::install_linguistics_catalogs(&mut startup, &mut profile)?;
    conduit_data::install_tabular_catalogs(&mut startup, &mut profile)?;
    conduit_finance::install_finance_catalogs(&mut startup, &mut profile)?;
    conduit_data::install_measurement_window_catalog(&mut startup, &mut profile)?;
    conduit_data::install_measurement_summary_catalog(&mut startup, &mut profile)?;
    conduit_data::install_measurement_threshold_catalog(&mut startup, &mut profile)?;
    conduit_data::install_measurement_plot_catalog(&mut startup, &mut profile)?;
    conduit_data::install_measurement_observation_catalog(&mut startup, &mut profile)?;
    conduit_little_seismograph_fixture::install_little_seismograph_fixture_catalog(
        &mut startup,
        &mut profile,
    )?;
    conduit_data::install_measurement_plot_source_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_job_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_print_catalogs(&mut startup, &mut profile)?;
    conduit_net::install_application_network_catalogs(&mut startup, &mut profile)?;
    conduit_net::install_typed_record_catalogs(&mut startup, &mut profile)?;
    conduit_net::install_ordered_record_queue_catalog(&mut startup, &mut profile)?;
    conduit_net::install_record_temporal_catalogs(&mut startup, &mut profile)?;
    conduit_net::install_record_transcript_catalog(&mut startup, &mut profile)?;
    conduit_net::install_record_delivery_status_catalog(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_robotics_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_robotics_structured_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_navigation_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_education_catalogs(&mut startup, &mut profile)?;
    conduit_chat::install_messaging_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_generalized_input_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_timed_pattern_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_timed_button_attempt_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_sequence_normalization_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_template_storage_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_final_normalized_pattern_catalogs(
        &mut startup,
        &mut profile,
    )?;
    conduit_semantic_catalog::install_pattern_comparison_catalogs(&mut startup, &mut profile)?;
    startup.insert(conduit_plot::KindSignature {
        kind: conduit_semantic_catalog::STRUCTURED_FACE_KIND.into(),
        startup_parameters: conduit_semantic_catalog::data_label_startup_signature(),
    })?;
    let comparison_face = conduit_semantic_catalog::structured_face_contract(
        conduit_semantic_catalog::PATTERN_COMPARISON_TYPE,
        &conduit_semantic_catalog::pattern_comparison_type(),
    );
    profile
        .insert_kind(comparison_face.into())
        .map_err(|error| error.to_string())?;
    conduit_alife::install_lenia_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_human_media_catalogs(&mut startup, &mut profile)?;
    conduit_chat::install_pool_chat_catalogs(&mut startup, &mut profile)?;
    conduit_net::install_network_bootstrap_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_reminder_catalogs(&mut startup, &mut profile)?;
    conduit_net::install_external_websocket_catalogs(&mut startup, &mut profile)?;
    conduit_chat::install_browser_chat_catalogs(&mut startup, &mut profile)?;
    conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile)?;
    conduit_tongues::install_research_catalogs(&mut startup, &mut profile)?;
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile)?;
    conduit_ai::install_model_text_catalog(&mut startup, &mut profile)?;
    conduit_ai::install_model_work_catalog(&mut startup, &mut profile)?;
    conduit_tutorial_plot::presenter::install_tutorial_presenter_catalog(
        &mut startup,
        &mut profile,
    )?;
    conduit_tongues::install_house_conversation_catalog(&mut startup, &mut profile)?;
    conduit_tongues::install_house_conversation_plot_catalog(&mut startup, &mut profile)?;
    conduit_chat::install_body_chat_catalog(&mut startup, &mut profile)?;
    conduit_chat::install_committed_chat_face_catalog(
        &mut startup,
        &mut profile,
        conduit_tongues::CHAT_MESSAGE_VALUE_KIND,
        conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND,
    )?;
    conduit_chat::install_committed_chat_turns_face_catalog(
        &mut startup,
        &mut profile,
        conduit_tongues::CHAT_MESSAGE_VALUE_KIND,
        conduit_tongues::COMMITTED_TURN_SPEECH_VALUE_KIND,
    )?;
    conduit_chat::install_episode_loop_catalog(&mut startup, &mut profile)?;
    conduit_chat::install_episode_resumable_memory_catalog(
        &conduit_chat::initial_episode_memory(),
        &mut startup,
        &mut profile,
    )?;
    conduit_semantic_catalog::install_microphone_pcm_catalogs(&mut startup, &mut profile)?;
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profile)?;
    conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profile)?;
    conduit_tongues::install_speech_synthesis_catalog(&mut startup, &mut profile)?;
    conduit_face::install_mask_plot_value_aliases(&mut startup)?;
    patchbay_application::install_patchbay_interaction_catalog(&mut startup, &mut profile)?;
    conduit_face::install_mask_mechanism_catalog(&mut startup, &mut profile)?;
    conduit_face::install_spoken_mask_catalog(&mut startup, &mut profile)?;
    conduit_pete::install_pete_situation_catalog(&mut startup, &mut profile)?;
    conduit_pete::install_pete_cognition_catalog(&mut startup, &mut profile)?;
    let experience = conduit_core::CheckedValueContract::new(
        conduit_chat::episode_experience_type()
            .profile()
            .map_err(|error| format!("episode experience profile: {error:?}"))?
            .value_kind()
            .clone(),
        conduit_chat::MAXIMUM_EPISODE_EXPERIENCE_BYTES as u32,
        Vec::new(),
    )
    .map_err(|error| format!("episode experience bound: {error:?}"))?;
    let reflection =
        conduit_core::CheckedValueContract::new(conduit_core::kind_id("value/u64"), 8, Vec::new())
            .map_err(|error| format!("reflection trigger: {error:?}"))?;
    conduit_semantic_catalog::install_current_sample_finite_kind(
        &experience,
        &reflection,
        &mut startup,
        &mut profile,
    )?;
    conduit_semantic_catalog::install_flow_coalesce_finite_kind(
        &experience,
        &mut startup,
        &mut profile,
    )?;
    conduit_pete::install_pete_memory_catalog(&mut startup, &mut profile)?;
    conduit_data::install_data_text_catalogs(&mut startup, &mut profile)?;
    startup.insert_value_kind_alias("SaveRequest", conduit_core::kind_id("data/save-request@1"))?;
    let text = conduit_core::CheckedValueContract::new(
        conduit_core::kind_id("value/text"),
        conduit_data::MAXIMUM_DATA_TEXT_BYTES,
        Vec::new(),
    )
    .map_err(|error| format!("invalid reviewed Text contract: {error:?}"))?;
    let save_request = conduit_core::CheckedValueContract::new(
        conduit_core::kind_id("data/save-request@1"),
        0,
        Vec::new(),
    )
    .map_err(|error| format!("invalid reviewed save request contract: {error:?}"))?;
    conduit_semantic_catalog::install_current_sample_kind(
        &text,
        &save_request,
        &mut startup,
        &mut profile,
    )?;
    Ok((startup, profile))
}

#[cfg(test)]
#[path = "catalogs_tests.rs"]
mod tests;
