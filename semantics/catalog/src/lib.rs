//! Curated assembly and discovery over contracts owned by semantic domain crates.
//!
//! Domain meaning belongs with its domain owner. This crate installs those
//! contracts into authoring catalogs and supplies cross-domain discovery data.

#![no_std]

extern crate alloc;
#[cfg(feature = "hosted-numerical-catalog-cache")]
extern crate std;
mod ambient_display;
mod ambient_home_observation;
pub use ambient_display::*;
pub use ambient_home_observation::*;

use alloc::vec;
use alloc::vec::Vec;
use conduit_core::{
    kind_id, present_host_call_requirement, resource_requirement, wait_host_call_requirement,
    HostCallRequirement, KindId, ResourceRequirement, FACE_RESOURCE_CLASS, TIMER_RESOURCE_CLASS,
};

mod functional_front;
mod normalized_quantity;
mod quantity_info;
pub use functional_front::{realization_offer, RealizationOfferIdentity};
pub use normalized_quantity::*;
pub use quantity_info::*;
mod saved_choice;
pub use saved_choice::*;
mod keyboard;
pub use keyboard::*;
mod application;
pub use application::*;
mod body_startup;
pub use body_startup::*;
mod pitch_tone;
pub use pitch_tone::*;
mod input_semantics;
pub use input_semantics::*;
mod text_state;
pub use text_state::*;
mod http;
pub use http::*;
mod resource_snapshot;
pub use resource_snapshot::*;
mod json;
pub use json::*;
mod structured_selector;
pub use structured_selector::*;
mod prepared_canonical_selector;
pub use prepared_canonical_selector::PreparedCanonicalSelector;
mod structured_values;
pub use structured_values::*;
mod flow_coalesce_finite;
pub use flow_coalesce_finite::*;
mod flow_pressure;
pub use flow_pressure::*;
mod diverse_structured_info;
pub use diverse_structured_info::*;
#[cfg(feature = "plot-catalog")]
mod experience_catalog;
#[cfg(feature = "plot-catalog")]
pub use experience_catalog::*;
mod experience_evidence;
pub use experience_evidence::*;
mod experience_evidence_codec;
pub use experience_evidence_codec::*;
#[cfg(feature = "plot-catalog")]
mod purpose_catalog;
#[cfg(feature = "plot-catalog")]
pub use purpose_catalog::*;
mod delivery_classification;
pub use delivery_classification::*;
mod vision;
pub use vision::*;
mod vision_realization;
pub use vision_realization::*;
mod vision_experience_catalog;
pub use vision_experience_catalog::*;
mod vision_experience_codec;
pub use vision_experience_codec::*;
mod vision_experience_motion_prepared;
pub use vision_experience_motion_prepared::*;
mod vision_experience_decode;
pub use vision_experience_decode::*;
mod vision_local_cv;
pub use vision_local_cv::*;
mod vision_continuous_local;
pub use vision_continuous_local::*;
mod vision_local_objects;
pub use vision_local_objects::*;
#[cfg(feature = "plot-catalog")]
mod vision_catalog;
#[cfg(feature = "plot-catalog")]
pub use vision_catalog::*;
#[cfg(feature = "plot-catalog")]
mod education;
#[cfg(feature = "plot-catalog")]
pub use education::*;
#[cfg(feature = "plot-catalog")]
mod education_realization;
#[cfg(feature = "plot-catalog")]
#[cfg(feature = "plot-catalog")]
pub use education_realization::*;
#[cfg(feature = "plot-catalog")]
mod education_catalog;
#[cfg(feature = "plot-catalog")]
pub use education_catalog::*;
mod generalized_input;
pub use generalized_input::*;
mod button_indicator;
pub use button_indicator::*;
mod generalized_input_realization;
pub use generalized_input_realization::*;
#[cfg(feature = "plot-catalog")]
mod generalized_input_catalog;
pub use conduit_process::*;
#[cfg(feature = "plot-catalog")]
pub use generalized_input_catalog::*;
#[cfg(feature = "plot-catalog")]
mod job_catalog;
mod print_catalog;
#[cfg(feature = "plot-catalog")]
pub use job_catalog::*;
pub use print_catalog::*;
mod palette_metadata;
#[cfg(feature = "plot-catalog")]
mod palette_projection;
mod tick;
pub use functional_front::startup_front;
pub use palette_metadata::*;
#[cfg(feature = "plot-catalog")]
pub use palette_projection::*;
pub use tick::*;
mod tick_face;
pub use tick_face::*;
mod pulse_face;
pub use pulse_face::*;
mod rhythm_face;
pub use rhythm_face::*;
mod face_bool;
pub use face_bool::*;
mod face_indicator;
pub use face_indicator::*;
mod face_composition;
pub use face_composition::*;
mod face_execution;
pub use face_execution::*;
mod browser_human_io;
pub use browser_human_io::*;
mod human_media_catalog;
pub use human_media_catalog::*;
mod emergency;
pub use emergency::*;
#[cfg(feature = "body-coordination-plan")]
mod body_coordination_plan;
#[cfg(feature = "body-coordination-plan")]
pub use body_coordination_plan::*;
mod graphics;
pub use graphics::*;
mod graphics_face;
pub use graphics_face::*;
mod time_every;
pub use time_every::*;
mod timing;
pub use timing::*;
#[cfg(feature = "plot-catalog")]
mod button_attempt_codec;
#[cfg(feature = "plot-catalog")]
mod timed_interval_codec;
#[cfg(feature = "plot-catalog")]
pub use button_attempt_codec::{
    BoundedButtonAttemptCodec, ButtonAttemptObservation, ButtonAttemptRefusal,
};
#[cfg(feature = "plot-catalog")]
pub use timed_interval_codec::BoundedIntervalCodec;
#[cfg(feature = "plot-catalog")]
mod sequence_normalization_codec;
#[cfg(feature = "plot-catalog")]
pub use sequence_normalization_codec::BoundedNormalizationCodec;
#[cfg(feature = "plot-catalog")]
mod timed_pattern;
#[cfg(feature = "plot-catalog")]
pub use timed_pattern::*;
#[cfg(feature = "plot-catalog")]
mod timed_button_attempt;
#[cfg(feature = "plot-catalog")]
pub use timed_button_attempt::*;
#[cfg(feature = "plot-catalog")]
mod sequence_normalization;
#[cfg(feature = "plot-catalog")]
pub use sequence_normalization::*;
#[cfg(feature = "plot-catalog")]
mod final_normalized_pattern;
#[cfg(feature = "plot-catalog")]
pub use final_normalized_pattern::*;
#[cfg(feature = "plot-catalog")]
mod pattern_comparison_codec;
#[cfg(feature = "plot-catalog")]
pub use pattern_comparison_codec::{BoundedPatternComparisonCodec, PatternComparisonInput};
#[cfg(feature = "plot-catalog")]
mod pattern_comparison;
#[cfg(feature = "plot-catalog")]
pub use pattern_comparison::*;
#[cfg(feature = "plot-catalog")]
mod template_collection;
#[cfg(feature = "plot-catalog")]
pub use template_collection::*;
#[cfg(feature = "plot-catalog")]
mod template_storage;
#[cfg(feature = "plot-catalog")]
pub use template_storage::*;
#[cfg(feature = "plot-catalog")]
mod recurrence_catalog;
#[cfg(feature = "plot-catalog")]
pub use recurrence_catalog::*;
#[cfg(feature = "plot-catalog")]
mod calendar_proposal_catalog;
#[cfg(feature = "plot-catalog")]
pub use calendar_proposal_catalog::*;
#[cfg(feature = "plot-catalog")]
mod calendar_provider_catalog;
#[cfg(feature = "plot-catalog")]
pub use calendar_provider_catalog::*;
mod schedule;
pub use schedule::*;
mod scheduled_job;
pub use scheduled_job::*;
#[cfg(feature = "plot-catalog")]
mod reminder_catalog;
#[cfg(feature = "plot-catalog")]
pub use reminder_catalog::*;
#[cfg(feature = "plot-catalog")]
mod schedule_realization;
#[cfg(feature = "plot-catalog")]
pub use schedule_realization::*;
#[cfg(feature = "plot-catalog")]
mod schedule_catalog;
#[cfg(feature = "plot-catalog")]
pub use schedule_catalog::*;
mod text_face;
pub use text_face::*;
mod text_transform;
pub use text_transform::*;
mod value_primitives;
pub use value_primitives::*;
#[cfg(feature = "text-lab-plan")]
mod text_lab_plan;
#[cfg(feature = "text-lab-plan")]
pub use text_lab_plan::*;
mod state_count;
pub use state_count::*;
mod state_toggle;
pub use state_toggle::*;
mod current_sample;
mod current_sample_finite;
pub use current_sample::*;
mod seeded_state;
pub use current_sample_finite::*;
pub use seeded_state::*;
mod combine_latest;
pub use combine_latest::*;
mod flow_zip;
mod value_pair;
pub use flow_zip::*;
pub use value_pair::*;
mod flow_zip_schema;
pub use flow_zip_schema::*;
mod flow_singleton;
pub use flow_singleton::*;
mod flow_concat_finite;
pub use flow_concat_finite::*;
mod flow_merge_finite;
pub use flow_merge_finite::*;
mod flow_zip_finite;
pub use flow_zip_finite::*;
mod flow_each;
pub use flow_each::*;
mod flow_collect;
pub use flow_collect::*;
mod flow_traverse;
pub use flow_traverse::*;
mod flow_select;
pub use flow_select::*;
mod flow_fold;
pub use flow_fold::*;
mod flow_scan;
pub use flow_scan::*;
mod flow_join_by_key;
pub use flow_join_by_key::*;
mod flow_state;
pub use flow_state::*;
mod flow_first;
pub use flow_first::*;
mod logic;
pub use logic::*;
mod math;
pub use math::*;
mod quantity_mapping;
pub use quantity_mapping::*;
mod signal_garden;
pub use signal_garden::*;

mod signal_garden_observation;
pub use signal_garden_observation::*;
#[cfg(feature = "plot-catalog")]
mod signal_garden_catalog;
#[cfg(feature = "plot-catalog")]
pub use signal_garden_catalog::*;
mod layout;
pub use layout::*;
mod patchbay_face;
pub use patchbay_face::*;
mod robotics;
pub use robotics::*;
mod robotics_hazard;
pub use robotics_hazard::*;
mod robotics_input;
pub use robotics_input::*;
mod navigation;
pub use navigation::*;
mod navigation_realization;
pub use navigation_realization::*;
mod navigation_control;
pub use navigation_control::*;
mod navigation_codec;
pub use navigation_codec::*;
mod navigation_codec_support;
pub use navigation_codec_support::NavigationCodecError;
mod navigation_goal_codec;
pub use navigation_goal_codec::*;
#[cfg(feature = "plot-catalog")]
mod robotics_catalog;
#[cfg(feature = "plot-catalog")]
pub use robotics_catalog::install_robotics_catalogs;
#[cfg(feature = "plot-catalog")]
mod robotics_structured_catalog;
#[cfg(feature = "plot-catalog")]
pub use robotics_structured_catalog::*;
#[cfg(feature = "plot-catalog")]
mod navigation_catalog;
#[cfg(feature = "plot-catalog")]
pub use navigation_catalog::*;
mod copy_file;
pub use copy_file::*;
mod sound;
pub use sound::*;
#[cfg(feature = "plot-catalog")]
mod audio_dsp_catalog;
#[cfg(feature = "plot-catalog")]
pub use audio_dsp_catalog::*;
#[cfg(feature = "plot-catalog")]
mod audio_dsp_frame_program;
#[cfg(feature = "plot-catalog")]
pub use audio_dsp_frame_program::{
    DspBlockControl, DspPcmBlockRefusal, LowPassRefusal, PreparedDspFrameProgram,
    PreparedDspPcmBlock, PreparedPcmLowPass, MAXIMUM_DSP_BLOCK_FRAMES,
};
#[cfg(feature = "plot-catalog")]
mod audio_dsp_package;
#[cfg(feature = "plot-catalog")]
pub use audio_dsp_package::*;
mod dsp_demand_contract;
pub use dsp_demand_contract::*;
mod audio_render_demand;
pub use audio_render_demand::*;
mod alife;
pub use alife::*;
mod music_input;
pub use music_input::*;
mod sound_compatibility;
pub use sound_compatibility::*;
mod sound_stream;
pub use sound_stream::*;
#[cfg(feature = "plot-catalog")]
mod sound_catalog;
#[cfg(feature = "plot-catalog")]
pub use sound_catalog::{
    install_audio_capture_push_to_talk_catalog, install_audio_continuous_play_catalog,
    install_audio_continuous_tone_catalog, install_audio_gain_catalog, install_audio_play_catalog,
    install_audio_tone_catalog, install_pcm_low_pass_catalog, install_sound_catalogs,
};
#[cfg(feature = "plot-catalog")]
mod structured_music_plot;
#[cfg(feature = "plot-catalog")]
pub use structured_music_plot::*;
mod supported_nucleus;
pub use supported_nucleus::*;

pub const PULSE_KIND: &str = "flow/pulse";
pub const SHOW_KIND: &str = "face/show";
pub const TEE_KIND: &str = "flow/tee";
pub const GATE_KIND: &str = "flow/gate";
pub const FIRST_KIND: &str = "flow/first";
pub const TICK_KIND: &str = "time/tick";
pub const LATEST_KIND: &str = "state/latest";
pub const STATE_SELECT_KIND: &str = "state/select";

pub const SIGNAL_VALUE_KIND: &str = "value/signal";
pub const TEXT_VALUE_KIND: &str = "value/text";

pub const IN_PORT: &str = "in";
pub const OUT_PORT: &str = "out";
pub const SIGNAL_PORT: &str = "signal";
pub const TEXT_PORT: &str = "text";
pub const TICK_PORT: &str = "tick";
pub const LEFT_PORT: &str = "left";
pub const RIGHT_PORT: &str = "right";
pub const ENABLE_PORT: &str = "enable";

mod contract;
pub use conduit_core::{KindConfigurationField, KindConfigurationRule, KindTerminalBehavior};
pub use contract::StandardKindContract;

mod authoring_catalog;
#[cfg(feature = "plot-catalog")]
mod palette_adapters;
pub use authoring_catalog::palette_contracts;
#[cfg(feature = "plot-catalog")]
pub use authoring_catalog::standard_profile_catalog;
#[cfg(feature = "plot-catalog")]
pub use palette_adapters::PaletteAdapterSuggestion;

pub fn standard_host_call_requirements(
    back_kind: &KindId,
    maximum_value_bytes: u32,
) -> Vec<HostCallRequirement> {
    match back_kind.as_str() {
        PULSE_KIND | TICK_KIND => vec![wait_host_call_requirement()],
        SHOW_KIND => vec![present_host_call_requirement(
            kind_id("face/stdout"),
            maximum_value_bytes,
        )],
        _ => Vec::new(),
    }
}

pub fn standard_resource_requirements(kind_id: &KindId) -> Vec<ResourceRequirement> {
    match kind_id.as_str() {
        PULSE_KIND | TICK_KIND => vec![resource_requirement(TIMER_RESOURCE_CLASS, 1)],
        SHOW_KIND => vec![resource_requirement(FACE_RESOURCE_CLASS, 1)],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod supported_nucleus_tests {
    use super::*;
    use alloc::collections::BTreeSet;

    #[test]
    fn supported_nucleus_contracts_are_typed_and_identity_unique() {
        let contracts = supported_nucleus_contracts();
        let identities = contracts
            .iter()
            .map(|contract| contract.kind_id.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(identities.len(), contracts.len());

        for contract in &contracts {
            assert!(contract.hosted_implementation_required);
            assert_eq!(
                contract.browser_manifestation_honest,
                matches!(
                    contract.kind_id.as_str(),
                    conduit_time::TIME_EVERY_KIND
                        | STATE_COUNT_KIND
                        | COUNT_FACE_KIND
                        | BOOL_FACE_KIND
                        | GRAPHICS_FACE_KIND
                        | PATCHBAY_FACE_KIND
                        | TEXT_FACE_KIND
                        | LAYOUT_VIEWPORT_KIND
                        | LAYOUT_INSET_KIND
                        | LAYOUT_ROW_KIND
                        | LAYOUT_COLUMN_KIND
                        | LAYOUT_STACK_KIND
                        | LAYOUT_ALIGN_KIND
                        | FACE_ICON_KIND
                        | FACE_FRAME_KIND
                        | FACE_BADGE_KIND
                        | GRAPHICS_RECT_KIND
                        | GRAPHICS_TEXT_KIND
                        | GRAPHICS_ICON_KIND
                )
            );
            assert!(!contract.pico_manifestation_honest);
            assert!(contract
                .inputs
                .iter()
                .chain(contract.outputs.iter())
                .all(|port| port.value_kind.as_str() != "value/any"));
        }
    }

    #[cfg(feature = "plot-catalog")]
    #[test]
    fn portable_profile_revisions_are_exact_without_reading_host_offers() {
        let catalog = standard_profile_catalog();

        for (contract, revision) in supported_nucleus_contracts_with_revisions() {
            let definition = catalog
                .get(&contract.kind_id)
                .expect("portable contract is present in the profile catalog");
            assert_eq!(definition.kind_contract_revision.as_str(), revision);
            assert_eq!(definition.inputs, contract.inputs);
            assert_eq!(definition.outputs, contract.outputs);
        }
    }
}

#[cfg(feature = "kernel-step")]
mod pattern_comparison_back;
#[cfg(feature = "kernel-step")]
pub use pattern_comparison_back::PatternComparisonBack;

#[cfg(feature = "kernel-step")]
mod template_storage_back;
#[cfg(feature = "kernel-step")]
pub use template_storage_back::TemplateStorageBack;
#[cfg(feature = "plot-catalog")]
mod template_store;
#[cfg(feature = "plot-catalog")]
pub use template_store::{BoundedTemplateStore, TemplateStoreRefusal};
#[cfg(feature = "kernel-step")]
mod final_pattern_back;
#[cfg(feature = "kernel-step")]
pub use final_pattern_back::FinalNormalizedPatternBack;
#[cfg(feature = "kernel-step")]
mod structured_selector_back;
#[cfg(feature = "kernel-step")]
pub use structured_selector_back::StructuredSelectorBack;

mod pure_expression;
pub use pure_expression::{pure_expression_contract, pure_filter_contract};
mod pure_expression_storage;
pub use pure_expression_storage::{
    prepare_qualified_resource_reference_some_contract,
    qualified_resource_reference_some_contract_retained_bytes,
    QualifiedSomeExpressionContractStorage,
};
#[cfg(feature = "kernel-step")]
mod pure_expression_back;
#[cfg(feature = "kernel-step")]
pub use pure_expression_back::PureExpressionBack;
#[cfg(feature = "kernel-step")]
mod prepared_expression_back;
#[cfg(feature = "kernel-step")]
pub use prepared_expression_back::{
    prepared_expression_bounds, PreparedExpressionBack, StaticExpressionBackRefusal,
    StaticScalarExpressionBack,
};
#[cfg(feature = "prepared-expression-session")]
mod prepared_expression_offer;
#[cfg(feature = "prepared-expression-session")]
pub use prepared_expression_offer::{
    prepare_expression_value, prepared_expression_value_offer, EXPRESSION_VALUE_IMPLEMENTATION,
    EXPRESSION_VALUE_PROFILE,
};

#[cfg(feature = "kernel-step")]
mod converted_equals_back;
#[cfg(feature = "kernel-step")]
pub use converted_equals_back::ConvertedEqualsBack;

mod numerical_realization;
pub use numerical_realization::*;
#[cfg(feature = "kernel-step")]
mod numerical_realization_back;
#[cfg(feature = "kernel-step")]
pub use numerical_realization_back::{FrozenNumericalReceipt, NumericalRealizationBack};

mod data_label;
pub use data_label::*;

mod audio_analysis;
pub use audio_analysis::*;

mod pcm_packing;
pub use pcm_packing::*;

#[cfg(feature = "plot-catalog")]
mod acoustic_control_catalog;
#[cfg(feature = "plot-catalog")]
pub use acoustic_control_catalog::*;

#[cfg(feature = "plot-catalog")]
mod resonator_projection_preparation;
#[cfg(feature = "plot-catalog")]
pub use resonator_projection_preparation::*;
#[cfg(feature = "plot-catalog")]
mod resonator_projection_report;
#[cfg(feature = "plot-catalog")]
pub use resonator_projection_report::*;

#[cfg(feature = "kernel-step")]
mod startup_chime_back;
#[cfg(feature = "kernel-step")]
pub use startup_chime_back::StartupChimeBack;

mod recording_domain_catalog;
pub use recording_domain_catalog::*;
mod quantity_observation_face;
pub use quantity_observation_face::*;

#[cfg(feature = "kernel-step")]
mod portable_operation;
#[cfg(feature = "kernel-step")]
pub use portable_operation::{
    PortableOperationBack, PortableOperationRefusal, PreparedPortableOperation,
};

#[cfg(feature = "kernel-step")]
mod ready_backs;
#[cfg(feature = "kernel-step")]
pub use ready_backs::{
    prepare_selected_operations, PreparedOperationFacts, PreparedOperationSelection, ReadyBacks,
    ReadyOperation, ReadyOperationSelection, ReadySoftwareOffers, SoftwareRefusal,
};

mod pcm_block;
pub use pcm_block::*;
