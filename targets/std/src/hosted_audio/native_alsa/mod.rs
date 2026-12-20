//! Prepared Linux ALSA endpoints with separate transfer and position evidence.

mod api;
mod capture;
mod device;
mod playback;

pub use capture::{NativeAlsaCapture, NativeAlsaRead, PreparedNativeAlsaCapture};
pub use playback::{NativeAlsaPlayback, PreparedNativeAlsaPlayback};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeAlsaRefusal {
    UncheckedLibrary,
    LibraryUnavailable,
    LibraryIdentityMismatch,
    MissingSymbol,
    StaleSelection,
    InvalidExtent,
    InvalidPosition,
    InvalidLifecycle,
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
