//! Ordinary Conduit realizations for Pete's Create hardware.

mod addressed_speech;
pub use addressed_speech::{
    pete_addressed_speech_utterance, pete_frame_from_committed_clip,
    pete_frame_from_recognized_clip, CaptureClockAnchor, CaptureClockRefusal, PeteAddressedSpeech,
    PeteRecognizedClipRefusal,
};
mod cognition;
mod cognition_homeostasis;
pub use cognition::*;

mod create_dock;
mod create_dock_kernel_operations;
mod create_dock_plan_validation;
mod create_dock_play;
mod create_drive_kernel_operations;
mod create_drive_lowering;
mod create_drive_offer;
mod create_drive_plan_validation;
mod create_drive_play;
mod create_indicator;
mod create_mode_service;
mod create_observation_execution_report;
mod create_observation_kernel_operations;
mod create_observation_offer;
mod create_observation_plan_validation;
mod create_observation_play;
mod create_observation_session;
mod create_odometry;
mod create_power_service;
mod create_restart_contract;
mod create_restart_service;
mod create_restart_validation;
mod create_safety_service;
mod create_sensor_lowering;
mod create_speaker;
mod create_speaker_play;
mod homeostasis;
mod homeostasis_catalog;
mod homeostasis_codec;
mod homeostasis_kernel;
mod imu_calibration_service;
mod imu_observation;
mod imu_play;
mod pete_deployment;
mod pete_experience;
mod pete_experience_context;
mod pete_experience_memory;
mod pete_memory;
mod pete_model_context;
mod pete_recollection;
mod pete_situation;
mod pete_workload;
mod physical_emergency;
mod planning;
mod profile;
#[cfg(test)]
mod proof;

pub use conduit_create_oi::*;
pub use create_dock::*;
pub use create_dock_play::*;
pub use create_drive_lowering::*;
pub use create_drive_offer::*;
pub use create_drive_play::*;
pub use create_indicator::*;
pub use create_mode_service::*;
pub use create_observation_execution_report::*;
pub use create_observation_offer::*;
pub use create_observation_play::*;
pub use create_observation_session::*;
pub use create_odometry::*;
pub use create_power_service::*;
pub use create_restart_contract::*;
pub use create_restart_service::*;
pub use create_safety_service::*;
pub use create_sensor_lowering::*;
pub use create_speaker::*;
pub use create_speaker_play::*;
pub use homeostasis::*;
pub use homeostasis_catalog::*;
pub use homeostasis_codec::*;
pub use homeostasis_kernel::*;
pub use imu_calibration_service::*;
pub use imu_observation::*;
pub use imu_play::*;
pub use pete_deployment::*;
pub use pete_experience::*;
pub use pete_experience_context::*;
pub use pete_experience_memory::*;
pub use pete_memory::*;
pub use pete_model_context::*;
pub use pete_recollection::*;
pub use pete_situation::*;
pub use pete_workload::*;
pub use physical_emergency::*;
pub use planning::*;
pub use profile::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_realization_ttl_profile_matches_portable_robotics_contract() {
        assert_eq!(
            MINIMUM_MOTION_TTL_MS,
            conduit_semantic_catalog::ROBOTICS_MINIMUM_MOTION_TTL_MS as u32
        );
        assert_eq!(
            MAXIMUM_MOTION_TTL_MS,
            conduit_semantic_catalog::ROBOTICS_MAXIMUM_MOTION_TTL_MS as u32
        );
    }
}
