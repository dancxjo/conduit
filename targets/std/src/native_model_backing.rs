//! Exact hosted CPU native-memory admission; ordinary model Gear integration is separate.
mod layout;
pub(crate) use layout::{Layout, MAX_PAYLOAD, MAX_PORTS};
mod ledger;
mod profile;
mod proof;
mod protocol;
mod regions;
mod supervisor;
mod worker;
pub use ledger::{BackingLedger, BackingRole, BackingSpan, SharedPoolUse};
pub use profile::{NativeBackingGrant, NativeBackingRefusal, NativeCpuProfile};
pub use supervisor::{NativeRequestId, PreparedNativeModel};
pub use worker::worker_main;

#[cfg(test)]
mod window_tests;
