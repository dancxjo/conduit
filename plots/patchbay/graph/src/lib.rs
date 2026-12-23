//! Host-neutral bounded Patchbay graph facts and checked-Plot projection.
#![no_std]

#[macro_use]
extern crate alloc;

mod prelude {
    pub use alloc::{borrow::ToOwned, string::String, vec::Vec};
}
pub mod authoring;
mod construction;
mod cord_source;
mod front_controls;
mod graph;
mod inspection;
mod projection_inspection;
pub use projection_inspection::*;
mod recursive_graph;
mod recursive_projection;
mod types;
pub use recursive_projection::{
    project_recursive_plot_gear, RecursivePlotGearProjection, RecursivePlotProjectionError,
};

pub use front_controls::{
    physical_interaction_value, project_controls as project_front_controls, FaceControl,
    FaceControlKind, FaceInteraction, MAX_FACE_CONTROLS,
};
pub use types::*;
