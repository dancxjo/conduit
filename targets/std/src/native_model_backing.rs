//! Exact hosted CPU native-memory admission; ordinary model Gear integration is separate.
mod file_identity;
mod ledger;
mod process_snapshot;
mod phonemizer;
mod profile;
#[cfg(feature = "native-model-backing")]
mod proof;
mod protocol;
mod ryan_local;
pub mod ryan_provider;
pub mod speech_frontend;
pub mod speech_pcm;
pub mod speech_stream;
pub mod speech_tokens;
mod supervisor;
pub mod tensor_wire;
#[cfg(feature = "native-model-backing")]
mod worker;
pub use ledger::{BackingLedger, BackingRole, BackingSpan, SharedPoolUse};
pub use profile::{NativeBackingGrant, NativeBackingRefusal, NativeCpuProfile};
pub use supervisor::{NativeRequestId, PreparedNativeModel, PreparedNativeSpeech};
#[cfg(feature = "native-model-backing")]
pub use worker::worker_main;
