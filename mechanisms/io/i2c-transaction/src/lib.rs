//! Class-neutral finite I2C transactions and exact admitted Host Call custody.
//! Device register/protocol knowledge belongs in authored checked Plots.
#![no_std]
extern crate alloc;
#[cfg(all(target_os = "linux", feature = "linux-i2c-dev"))]
extern crate std;
pub mod contract;
pub mod decode;
#[cfg(feature = "operation-factory")]
mod factory;
pub mod installation;
#[cfg(all(target_os = "linux", feature = "linux-i2c-dev"))]
pub mod linux;
pub mod owner;
pub mod result;
pub mod transaction;
#[cfg(feature = "operation-factory")]
pub use factory::I2cOperationFactory;
pub use transaction::{I2cDisposition, I2cProvider, I2cTransaction};
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
