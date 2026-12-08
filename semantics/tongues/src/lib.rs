//! Bounded brownfield adaptation of one exact Tongues starter.

#[allow(dead_code)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/semantic_types.rs"));
}

pub use generated::{
    CommittedClipTurn, CommittedUserMessage, HouseGenerationRequest,
    LiveConversationSpeechRequirements, RecognitionTextRefusal, RecognizedSpeechText,
    SpeakableSegment, SpeechCommitReason, SpeechCommitRefusal, SpeechDigest, SpeechOutcome,
    SpeechOutcomePlayed, SpeechOutcomeWavArtifact, SpeechOutputCondition, SpeechRecognitionAttempt,
    SpeechRecognitionAudioDigest, SpeechRecognitionDisposition, SpeechRecognitionProviderIdentity,
    SpeechRecognitionRefusal, SpeechRecognitionResult, SpeechRecognitionResultNoSpeech,
    SpeechRecognitionResultRecognized, SpeechRecognitionValueError, SpeechSign, SpeechSignDegraded,
    SpeechSignFailed, SpeechSignPresented, SpeechSignReason, SpeechSignRefused,
    SpeechSignSynthesized, StreamingRecognitionRefusal,
};

mod analysis;
mod analysis_math;
mod committed_turn_projection;
mod contract;
mod endpoint_contract;
mod endpoint_pcm;
mod energy_endpoint;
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
mod waveform_pcm;
pub use waveform_pcm::{PreparedWaveformPcm, WaveformPcmRefusal};
mod reply_speech;
mod speech_commit;
mod speech_recognition;
mod streaming_recognition;

pub use analysis::*;
pub use committed_turn_projection::{
    ADDRESSED_CLIP_TO_TEXT_KIND, ADDRESSED_TURN_TO_TEXT_KIND, TURN_ADDRESS_KEY,
    addressed_clip_to_text_semantic_contract, addressed_turn_to_text_semantic_contract,
    committed_clip_transcript, project_committed_turn_into,
};
pub use contract::*;
pub use endpoint_contract::{SPEECH_ENDPOINT_KIND, speech_endpoint_contract};
pub use endpoint_pcm::*;
pub use energy_endpoint::{EnergyEndpoint, EnergyEndpointReason};
#[cfg(feature = "speech")]
pub use execution::*;
pub use house_conversation::*;
pub use live_conversation::*;
#[cfg(feature = "speech")]
pub use planning::*;
#[cfg(feature = "speech")]
pub use realization::*;
pub use recognition_adapters::*;
pub use reply_speech::*;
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
