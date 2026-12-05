//! Checked ambient observation contracts and bounded Face projection.
#![no_std]
extern crate alloc;
#[cfg(feature = "hosted-catalog-cache")]
extern crate std;
mod types;
mod wallpaper_selection;
pub use types::{
    install_ambient_display_types, prepare_ambient_display_types, AMBIENT_DISPLAY_TYPES_SOURCE,
};
pub use wallpaper_selection::{
    PreparedWallpaperSelection, SelectionRefusal, WallpaperImageMetadata, WALLPAPER_DECK_LEN,
};

mod availability;
mod civil;
mod face;
mod home;
mod home_composition;
mod projection_memory;
mod subject_identity;

pub const AMBIENT_HOME_MAXIMUM_BYTES: u32 = 8192;
pub use face::{AmbientFaceRefusal, PreparedAmbientFaces};
pub use home_composition::PreparedAmbientHomeComposition;
pub use projection_memory::{
    ambient_fragment_backing_bytes, ambient_home_fragment_backing_bound,
    ambient_home_workspace_bytes,
};
pub use subject_identity::{ambient_clock_subject_refs, AmbientClockSubjectRefs};

#[cfg(test)]
mod test_fixtures;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod wallpaper_selection_tests;
