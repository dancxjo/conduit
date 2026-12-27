//! Catalog assembly owned by the canonical Plot editor entrance.

use conduit_plot::{ProfileCatalog, StartupCatalog};

use crate::PlotEditorError;

pub(crate) fn standard_catalogs() -> Result<(StartupCatalog, ProfileCatalog), PlotEditorError> {
    // Compiled semantic contracts are immutable. Each editor receives its own
    // copy so source-local declarations never enter another editor's catalog.
    static CATALOGS: std::sync::OnceLock<
        Result<(StartupCatalog, ProfileCatalog), PlotEditorError>,
    > = std::sync::OnceLock::new();
    CATALOGS.get_or_init(prepare_standard_catalogs).clone()
}

fn prepare_standard_catalogs() -> Result<(StartupCatalog, ProfileCatalog), PlotEditorError> {
    let mut startup = conduit_plot::checked_physical_catalog_for_document(
        &conduit_plot::parse_syntax_document(""),
        &StartupCatalog::new(),
    )
    .map_err(|error| PlotEditorError::Catalog(format!("{error:?}")))?;
    let mut profile = ProfileCatalog::new();
    conduit_todo_plot::install_todo_catalogs(&mut startup, &mut profile, "Groceries")
        .map_err(PlotEditorError::Catalog)?;
    conduit_face::install_mask_plot_value_aliases(&mut startup)
        .map_err(PlotEditorError::Catalog)?;
    patchbay_application::install_patchbay_interaction_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_flow_state_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_text_state_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_text::install_morse_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_net::install_typed_record_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_net::install_record_temporal_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_net::install_ordered_record_queue_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_body_startup_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_time::install_tick_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_time::install_time_every_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_ambient_display_types(&mut startup)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_resident_wallpaper_kinds(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_ambient_clock_kind(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_ambient_clock_face_kind(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_ambient_home_observation_kind(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_ambient_home_face_kind(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_quantity_observation_face_kind(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_reported_generation_face_kind(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_environment_recording_history_kind(
        &mut startup,
        &mut profile,
    )
    .map_err(PlotEditorError::Catalog)?;
    conduit_time::install_rhythm_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_pulse_face_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_rhythm_face_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_timing_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_count_pipeline_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_logic_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_math_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_quantity_mapping_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_quantity_info_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_normalized_quantity_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_layout_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_face_composition_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_graphics_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_keyboard_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_button_indicator_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_indicator_face_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_input_semantic_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_saved_choice_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_data::install_measurement_observation_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_data::install_measurement_window_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_data::install_measurement_summary_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_data::install_measurement_threshold_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_data::install_measurement_plot_catalog(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_little_seismograph_fixture::install_little_seismograph_fixture_catalog(
        &mut startup,
        &mut profile,
    )
    .map_err(PlotEditorError::Catalog)?;
    conduit_speech::authoring::install(&mut startup).map_err(PlotEditorError::Catalog)?;
    conduit_speech::ipa_constructors::install(&mut startup, &mut profile)
        .map_err(PlotEditorError::Catalog)?;
    conduit_speech::ipa_constructors::install_notation(&mut startup, &profile)
        .map_err(PlotEditorError::Catalog)?;
    Ok((startup, profile))
}

#[cfg(test)]
mod tests {
    use super::standard_catalogs;

    #[test]
    fn prepared_editor_catalog_keeps_source_local_types_private() {
        let (mut first, _) = standard_catalogs().unwrap();
        let (second, _) = standard_catalogs().unwrap();
        let admitted = conduit_plot::checked_physical_catalog_for_document(
            &conduit_plot::parse_syntax_document(""),
            &second,
        )
        .unwrap();
        assert_eq!(second, admitted);
        let local = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document("type EditorLocal = Text <= 8B\n"),
            &second,
        )
        .unwrap();
        first
            .insert_checked_native_type("EditorLocal", &local.native_types[0])
            .unwrap();
        assert_ne!(first, second);
        assert_eq!(second, standard_catalogs().unwrap().0);
    }

    #[test]
    fn standard_editor_catalog_checks_the_canonical_morse_network() {
        let source = include_str!("../../../../../plots/morse-network/main.conduit");
        let editor = crate::PlotEditor::from_source(
            "plots/morse-network/main.conduit".into(),
            source.into(),
        )
        .unwrap();
        assert!(
            editor.view().checked.source_document_id.is_some(),
            "{:?}",
            editor.view().checked.diagnostics
        );
    }

    #[test]
    fn standard_editor_catalog_checks_the_canonical_little_seismograph() {
        let source = include_str!("../../../../../plots/little-seismograph/main.conduit");
        let editor = crate::PlotEditor::from_source(
            "plots/little-seismograph/main.conduit".into(),
            source.into(),
        )
        .unwrap();
        assert!(
            editor
                .view()
                .checked
                .plots
                .iter()
                .any(|plot| plot.name == "little-seismograph-display"),
            "{:?}",
            editor.view().checked.diagnostics
        );
    }
}
