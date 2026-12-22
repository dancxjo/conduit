//! Selected IMAGE BodyKernel/file/process CPU qualification. Fixture-advertised
//! directory grants/pools are explicit Root admission, not installed producer
//! authentication, disk reservation, application ACK or power-loss evidence.
#![cfg(target_os = "linux")]
#[path = "body_residence/allocation.rs"]
mod allocation;
#[path = "body_residence/body.rs"]
mod body;
#[path = "body_residence/execution.rs"]
mod execution;
#[path = "body_residence/host.rs"]
mod host;
#[path = "body_residence/qualification.rs"]
mod qualification;
#[path = "body_residence/residence.rs"]
mod residence;
#[path = "body_residence/source.rs"]
mod source;

#[path = "body_residence/refusal.rs"]
mod refusal;

#[path = "body_residence/readback.rs"]
mod readback;

#[path = "body_residence/initializer_storage.rs"]
mod initializer_storage;

#[path = "body_residence/directory_escape.rs"]
mod directory_escape;

#[path = "body_residence/process_loss.rs"]
mod process_loss;
