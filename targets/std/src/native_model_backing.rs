//! Exact hosted CPU native-memory admission; ordinary model Gear integration is separate.
mod ledger;
mod profile;
pub mod ryan_provider;
mod ryan_local;
mod proof;
mod protocol;
pub mod speech_frontend;
pub mod speech_pcm;
pub mod speech_stream;
pub mod speech_tokens;
mod supervisor;
pub mod tensor_wire;
mod worker;
pub use ledger::{BackingLedger, BackingRole, BackingSpan, SharedPoolUse};
pub use profile::{NativeBackingGrant, NativeBackingRefusal, NativeCpuProfile};
pub use supervisor::{NativeRequestId, PreparedNativeModel, PreparedNativeSpeech};
pub use worker::worker_main;
