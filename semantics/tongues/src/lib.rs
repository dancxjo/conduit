//! Bounded brownfield adaptation of one exact Tongues starter.

#[allow(dead_code)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/semantic_types.rs"));
}

pub use generated::{
    CommittedUserMessage, HouseGenerationRequest, LiveConversationSpeechRequirements,
    RecognitionTextRefusal, RecognizedSpeechText, SpeakableSegment, SpeechCommitReason,
    SpeechCommitRefusal, SpeechDigest, SpeechOutcome, SpeechOutcomePlayed,
    SpeechOutcomeWavArtifact, SpeechOutputCondition, SpeechRecognitionAttempt,
    SpeechRecognitionAudioDigest, SpeechRecognitionDisposition, SpeechRecognitionProviderIdentity,
    SpeechRecognitionRefusal, SpeechRecognitionResult, SpeechRecognitionResultNoSpeech,
    SpeechRecognitionResultRecognized, SpeechRecognitionValueError, SpeechSign, SpeechSignDegraded,
    SpeechSignFailed, SpeechSignPresented, SpeechSignReason, SpeechSignRefused,
    SpeechSignSynthesized, StreamingRecognitionRefusal,
};

mod endpoint_pcm;
mod endpoint_settings;
pub use endpoint_settings::*;
mod energy_endpoint;
pub use endpoint_pcm::*;
pub use energy_endpoint::*;

mod analysis;
mod analysis_math;
mod committed_turn_speech;
mod contract;
#[cfg(feature = "speech")]
mod execution;
mod house_conversation;
mod live_conversation;
#[cfg(feature = "speech")]
mod pcm;
#[cfg(feature = "speech")]
mod planning;
#[cfg(feature = "speech")]
mod realization;
mod recognition_adapters;
mod research_compute;
mod research_data;
mod research_math;
mod research_model;
mod research_plot;
mod research_report;
#[cfg(feature = "speech")]
mod signs;
#[cfg(feature = "speech")]
mod specimen;
mod speech_commit;
pub use committed_turn_speech::*;
mod speech_recognition;
mod streaming_recognition;

pub use analysis::*;
pub use contract::*;
#[cfg(feature = "speech")]
pub use execution::*;
pub use house_conversation::*;
pub use live_conversation::*;
#[cfg(feature = "speech")]
pub use planning::*;
#[cfg(feature = "speech")]
pub use realization::*;
pub use recognition_adapters::*;
pub use research_compute::*;
pub use research_data::*;
pub use research_model::*;
pub use research_plot::*;
pub use research_report::*;
#[cfg(feature = "speech")]
pub use specimen::*;
pub use speech_commit::*;
pub use speech_recognition::*;
pub use streaming_recognition::*;
