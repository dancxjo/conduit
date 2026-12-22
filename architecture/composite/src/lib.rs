//! Kernel-backed execution for exact composite definitions.

#![no_std]

#[macro_use]
extern crate alloc;
#[cfg(test)]
extern crate std;

mod prelude {
    pub use alloc::boxed::Box;
    pub use alloc::string::{String, ToString};
    pub use alloc::vec::Vec;
}

mod boundary;
mod bounded_activation;
mod bounded_fold_activation;
mod bounded_scan_activation;
mod canonical_export;
mod child;
mod region_kernel;
pub use child::{ChildExecutionError, ChildTerminalError, ChildTransportError};
pub use region_kernel::{PreparedRegionKernel, RegionMemoryReceipt};
mod current_sample;
mod definition;
mod flow_singleton;
pub use flow_singleton::FlowSingletonBack;
mod flow_concat_finite;
pub use flow_concat_finite::FlowConcatFiniteBack;
mod flow_merge_finite;
mod flow_select;
mod flow_zip;
mod value_pair;
pub use value_pair::ValuePairBack;
mod kernel_executor;
mod operation;
mod planned_activation;
mod reusable_value_pool;
mod seeded_state;
#[cfg(test)]
mod test_support;

pub use bounded_activation::*;
pub use bounded_fold_activation::*;
pub use bounded_scan_activation::*;
pub use current_sample::CurrentSampleBack;
pub use definition::*;
pub use flow_merge_finite::FlowMergeFiniteBack;
pub use flow_select::*;
pub use flow_zip::{FlowZipBack, FlowZipExactBack};
pub use kernel_executor::*;
pub use operation::*;
pub use planned_activation::*;
pub use seeded_state::SeededStateBack;

mod kernel_each_back;
mod kernel_fold_back;
mod kernel_scan_back;
pub use kernel_each_back::KernelEachBack;
pub use kernel_fold_back::KernelFoldBack;
pub use kernel_scan_back::KernelScanBack;
