//! Prepared Linux ALSA endpoints with separate transfer and position evidence.

mod api;
mod capture;
mod device;
mod pcm_input;
mod playback;
mod selection;

use std::{path::Path, rc::Rc};

/// One verified installed library shared by explicitly prepared endpoints.
/// Loading the library neither opens PCM nor selects either endpoint.
#[derive(Clone)]
pub struct PreparedNativeAlsaLibrary(Rc<api::AlsaApi>);

impl PreparedNativeAlsaLibrary {
    pub fn prepare(path: &Path, sha256: [u8; 32]) -> Result<Self, NativeAlsaRefusal> {
        Ok(Self(Rc::new(api::AlsaApi::prepare(path, sha256)?)))
    }
}

pub use capture::{NativeAlsaCapture, NativeAlsaRead, PreparedNativeAlsaCapture};
pub use pcm_input::{NativePcmInput, NativePcmInputProgress, NativePcmInputRefusal};
pub use playback::{NativeAlsaDrain, NativeAlsaPlayback, PreparedNativeAlsaPlayback};
pub use selection::NativeAlsaEndpointIdentity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeAlsaRefusal {
    UncheckedLibrary,
    LibraryUnavailable,
    LibraryIdentityMismatch,
    MissingSymbol,
    StaleSelection,
    AmbiguousSelection,
    DiscoveryIdentityMismatch,
    InvalidExtent,
    InvalidPosition,
    InvalidLifecycle,
    UnconfirmedDrain,
    DeviceError(i64),
    Underrun,
    Overrun,
    ProviderLost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeAlsaWrite {
    Pending,
    Accepted(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeAlsaPosition {
    pub device_frame: u64,
    pub monotonic_ns: u64,
}
