#![cfg(target_os = "linux")]
//! Actual application Sources through selected-IMAGE publication and ordinary
//! BodyKernel/file/process paths; matching adds non-IMAGE later Plays. Root
//! grants/pools and acquisition are CPU fixtures. Recording adds actual sealed
//! chunk file publication/readback; no resident recorder, producer authentication,
//! ACK/retirement or release claim.
#[path = "body_residence/allocation.rs"]
mod allocation;
#[path = "environment_catalogue_body/body.rs"]
mod body;
#[path = "../../../bodies/environment/make/tests/catalogue_checkpoint/catalogue.rs"]
mod catalogue;
#[path = "../../../bodies/environment/make/tests/catalogue_checkpoint/source.rs"]
mod catalogue_source;
#[path = "body_residence/host.rs"]
mod host;
// The imported generic runner also exposes a neutral input convenience which
// this application does not use: its actual authored input is `catalog`.
#[allow(dead_code)]
#[path = "body_residence/execution.rs"]
mod execution;
// Reuse actual independent grant/local-binding fixtures, not a new protocol.
#[path = "environment_catalogue_body/fixture.rs"]
mod fixture;
#[path = "environment_catalogue_body/reentry.rs"]
mod reentry;
#[path = "environment_catalogue_body/refusal.rs"]
mod refusal;
#[allow(dead_code)]
#[path = "body_residence/residence.rs"]
mod residence;
#[path = "environment_catalogue_body/source.rs"]
mod source;

#[path = "environment_catalogue_body/matching.rs"]
mod matching;

#[path = "environment_catalogue_body/recording.rs"]
mod recording;
