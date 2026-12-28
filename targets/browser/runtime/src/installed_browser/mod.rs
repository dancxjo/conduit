//! Finite implementation registry installed by the ordinary browser Host.

pub(crate) mod application;
pub(crate) mod audio_filter;
pub(crate) mod audio_gain;
pub(crate) mod audio_io;
pub(crate) mod audio_tone;
mod back;
pub(crate) mod body_startup;
mod button_indicator;
mod deadline;
mod debounce;
mod delay;
mod deterministic_garden_source;
mod distance_frequency;
pub(crate) mod typed_state;
pub(crate) use conduit_browser_mask_offer as dom_mask;
mod ambient_clock;
pub(crate) mod ambient_clock_face;
pub(crate) mod ambient_home;
#[cfg(test)]
pub(crate) mod ambient_home_route_tests;
pub(crate) mod ambient_wallpaper;
pub(crate) mod ambient_wallpaper_face;
pub(crate) mod body_state;
mod face;
mod factory;
mod final_normalized_pattern;
mod flow_collect;
pub(crate) mod garden_step;
pub(crate) mod historical;
mod input;
mod inventory;
pub(crate) mod json;
pub(crate) mod keymap;
mod layout;
mod limits;
mod linguistics;
mod little_seismograph_source;
mod logic;
mod math;
pub(crate) mod measurement_authoring;
mod measurement_face;
pub(crate) mod measurement_hysteresis;
pub(crate) mod measurement_limits;
mod measurement_observation;
pub(crate) mod measurement_plot;
pub(crate) mod measurement_summary;
pub(crate) mod measurement_window;
mod membership_offer;
mod morse;
mod morse_composition;
mod normalized_quantity;
pub mod patchbay_ingress;
pub(crate) mod patchbay_owner_installation;
mod phase_synchronization;
pub(crate) mod pitch_tone;
mod pointer;
pub(crate) mod pointer_selector;
mod pulse_face;
mod pulse_observation;
pub(crate) mod pure_expression;
mod quantity;
pub(crate) mod quantity_conversion;
mod quantity_output;
pub(crate) mod record_delivery;
pub(crate) mod record_queue;
mod record_temporal;
mod record_transcript;
pub(crate) mod replay_control;
pub(crate) mod replay_source;
pub(crate) mod resource;
mod rhythm_face;
mod rhythm_state;
pub(crate) mod saved_choice;
pub(crate) mod startup_chime;
mod state_time;
pub(crate) mod stem;
pub(crate) mod stroke_capture;
pub(crate) mod structured_selector;
pub(crate) mod template_storage;
mod text;
pub(crate) mod text_state;
pub(crate) mod thermostat;
pub(crate) mod thermostat_child_bound;
pub(crate) mod thermostat_scan_offer;
mod tick;
mod time_sample;
mod time_window;
pub(crate) mod timing;
pub(crate) mod tutorial_presenter;
pub(crate) mod typed_record;
mod values;

#[cfg(test)]
mod secret_knock_trigger_plan;

pub(crate) use application::EVENT_OPERATION as APPLICATION_EVENT_OPERATION;
pub(crate) use back::BrowserBack;
pub(crate) use factory::{
    advertisement, backs, catalogs, factory, local_bases, selected_human_machinery,
    BrowserInstallation, BrowserManifestation,
};
pub(crate) use factory::{advertisement_for_face, catalogs_for_face, execution_capability_ids};
pub(crate) use input::{BUTTON_EVENT_OPERATION, KEY_EVENT_OPERATION};
pub(crate) use inventory::inventory;
pub(crate) use limits::{
    envelope_limits, BROWSER_HOST_CALLS_PER_GEAR, BROWSER_HOST_CALL_BINDINGS,
    BROWSER_PENDING_REQUESTS, BROWSER_PORTS_PER_GEAR, BROWSER_QUEUE_SLOTS, BROWSER_ROUTE_SLOTS,
    BROWSER_ROUTE_TARGETS, BROWSER_SIGN_ITEMS, BROWSER_TOTAL_VALUE_BYTES, BROWSER_VALUE_ITEMS,
    MAXIMUM_BROWSER_CORDS, MAXIMUM_BROWSER_GEARS, MAXIMUM_BROWSER_PLOT_CORDS,
    MAXIMUM_BROWSER_PLOT_GEARS, MAXIMUM_BROWSER_STORED_VALUE_BYTES, MAXIMUM_BROWSER_VALUE_BYTES,
    NORMALIZED_POINTER_VALUE_BYTES,
};
pub(crate) use membership_offer::{advertisement as membership_advertisement, select_ambient_home};
pub(crate) use normalized_quantity::{
    transform as normalize_quantity, transform_ratio as normalize_ratio,
    HOST_CALL as NORMALIZE_QUANTITY_OPERATION, RATIO_HOST_CALL as NORMALIZE_RATIO_OPERATION,
};

fn record_delivery_refusal_detail(refusal: conduit_net::RecordDeliveryRefusal) -> u16 {
    use conduit_net::RecordDeliveryRefusal::*;
    match refusal {
        EmptyCorrelation => 1,
        CorrelationTooLong => 2,
        EmptyFrame => 3,
        FrameTooLarge => 4,
        InvalidTransition => 5,
        InvalidPartialProgress => 6,
        EmptyReceipt => 7,
        ReceiptTooLong => 8,
        OutputTooSmall => 9,
        MalformedWire => 10,
        ObservationIdentityMismatch => 11,
    }
}
pub(crate) use pointer::HOST_CALL as POINTER_EVENT_OPERATION;
pub(crate) use quantity::{
    configuration as prepare_quantity_mapping, transform as transform_quantity,
    HOST_CALL as QUANTITY_HOST_CALL,
};
pub(crate) use quantity_output::{
    decode as decode_quantity_leaf, wrap as wrap_quantity,
    WRAP_OPERATION as QUANTITY_WRAP_OPERATION,
};
pub(crate) use state_time::BROWSER_TIMER_MAXIMUM_MILLIS;

#[cfg(test)]
pub(crate) mod test_json;

#[cfg(test)]
pub(crate) mod test_timing_sink;

#[cfg(test)]
pub(crate) mod test_replay_sink;

#[cfg(test)]
pub(crate) mod test_stroke_sink;

#[cfg(test)]
pub(crate) mod test_garden_sink;
#[cfg(test)]
pub(crate) mod test_measurement_sink;

#[cfg(test)]
pub(crate) mod test_measurement_observation_sink;

#[cfg(test)]
pub(crate) mod test_measurement_decision_sink;

pub(crate) mod button_attempt;

pub(crate) mod catalogs;

pub(crate) mod normalized_face;
pub(crate) use catalogs::FaceProfile;

pub(crate) mod pattern_comparison;

pub(crate) mod comparison_face;

pub(crate) mod text_editor;
