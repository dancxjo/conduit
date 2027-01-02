#![no_std]
//! Shared immutable snapshot records; no storage executor or authority issuer.
extern crate alloc;
#[cfg(test)]
#[macro_use]
extern crate std;
#[cfg(all(not(test), feature = "std"))]
extern crate std;
pub mod append;
pub mod nor;
mod record;
pub use record::*;
mod typed;
pub use typed::{SnapshotPreparationRefusal, SnapshotValueRefusal, TypedSnapshotOperation};
#[cfg(test)]
mod tests;

#[cfg(feature = "kernel-step")]
mod publication;
#[cfg(feature = "kernel-step")]
pub use publication::{SnapshotCommitObserver, SnapshotContentValidator, SnapshotPublicationBack};
