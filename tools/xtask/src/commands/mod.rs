pub mod audio;
pub mod avr;
pub mod bluetooth;
pub mod body;
pub mod body_coordination;
pub(crate) mod body_journey_track;
mod body_membership_demo;
pub mod browser;
pub mod button_indicator;
pub mod calendar_google;
pub mod catalog;
pub mod check;
pub mod ci;
#[path = "../../../../targets/conduitos/make/xtask/mod.rs"]
pub mod conduitos;
pub mod demo;
pub mod device_protocols;
pub mod distributed_lenia;
pub mod doctor;
pub mod esp32_firmware;
pub mod evidence;
pub mod evidence_little_life;
pub mod handbook;
pub mod host;
mod host_configuration_prompt;
pub mod integrate;
pub mod light_switch;
mod local_model_pool_receipt;
pub mod messaging_github;
pub mod midi;
pub mod notebook;
pub mod ollama_embodiment;
pub mod ollama_planning_advice;
pub mod palette_icons;
mod pete_replay;
mod pete_conversation_audio;
mod pete_conversation_cognition;
mod pete_conversation_plan;
mod pete_std_cognition;
pub mod pete_std_create;
pub mod pete_std_drive;
pub mod pete_std_indicator;
pub mod pete_std_observe;
pub mod pete_std_speaker;
#[cfg(test)]
mod pete_std_test_support;
pub mod pete_workload_check;
#[path = "../../../../targets/rp2040/firmware/pico-w-signal/make/xtask/mod.rs"]
pub mod pico;
pub mod plots;
pub mod proofs;
pub mod prove;
pub mod r1_recovery;
pub mod setup;
pub mod todo_journey;
pub mod toggle;
pub mod tongues;
pub mod unifont_subset;
pub mod workspace;

pub mod native_speech;

pub mod model_authoring;

pub mod runtime_performance;
