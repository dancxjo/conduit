//! Exact checked loading and the narrow ALSA PCM ABI used by the native writer.

use sha2::{Digest, Sha256};
use std::{
    ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CString},
    fs::File,
    io::Read,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::Path,
    ptr::NonNull,
};

use super::NativeAlsaRefusal;

pub(super) type PcmPtr = *mut c_void;
pub(super) type StatusPtr = *mut c_void;
pub(super) type SoftwarePtr = *mut c_void;

struct Library {
    handle: NonNull<c_void>,
    _descriptor: File,
}

impl Drop for Library {
    fn drop(&mut self) {
        // Symbol users are fields of the API, which owns this handle for their lifetime.
        unsafe { libc::dlclose(self.handle.as_ptr()) };
    }
}

macro_rules! alsa_api {
    ($($field:ident : ($signature:ty) => $symbol:literal),+ $(,)?) => {
        pub(super) struct AlsaApi {
            _library: Library,
            $(pub(super) $field: $signature),+
        }

        impl AlsaApi {
            fn load(library: Library) -> Result<Self, NativeAlsaRefusal> {
                $(
                    // Each function is copied with the declared ALSA C ABI. The
                    // checked library handle stays alive in the returned value.
                    let symbol = unsafe { libc::dlsym(library.handle.as_ptr(), $symbol.as_ptr()) };
                    if symbol.is_null() {
                        return Err(NativeAlsaRefusal::MissingSymbol);
                    }
                    let $field = unsafe { std::mem::transmute::<*mut c_void, $signature>(symbol) };
                )+
                Ok(Self { _library: library, $($field),+ })
            }
        }
    };
}

alsa_api! {
    open: (unsafe extern "C" fn(*mut PcmPtr, *const c_char, c_int, c_int) -> c_int) => c"snd_pcm_open",
    close: (unsafe extern "C" fn(PcmPtr) -> c_int) => c"snd_pcm_close",
    drain: (unsafe extern "C" fn(PcmPtr) -> c_int) => c"snd_pcm_drain",
    drop_pcm: (unsafe extern "C" fn(PcmPtr) -> c_int) => c"snd_pcm_drop",
    set_params: (unsafe extern "C" fn(PcmPtr, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int) => c"snd_pcm_set_params",
    software_malloc: (unsafe extern "C" fn(*mut SoftwarePtr) -> c_int) => c"snd_pcm_sw_params_malloc",
    software_free: (unsafe extern "C" fn(SoftwarePtr)) => c"snd_pcm_sw_params_free",
    software_current: (unsafe extern "C" fn(PcmPtr, SoftwarePtr) -> c_int) => c"snd_pcm_sw_params_current",
    set_timestamp_mode: (unsafe extern "C" fn(PcmPtr, SoftwarePtr, c_int) -> c_int) => c"snd_pcm_sw_params_set_tstamp_mode",
    set_timestamp_type: (unsafe extern "C" fn(PcmPtr, SoftwarePtr, c_int) -> c_int) => c"snd_pcm_sw_params_set_tstamp_type",
    set_start_threshold: (unsafe extern "C" fn(PcmPtr, SoftwarePtr, c_ulong) -> c_int) => c"snd_pcm_sw_params_set_start_threshold",
    set_software: (unsafe extern "C" fn(PcmPtr, SoftwarePtr) -> c_int) => c"snd_pcm_sw_params",
    status_malloc: (unsafe extern "C" fn(*mut StatusPtr) -> c_int) => c"snd_pcm_status_malloc",
    status_free: (unsafe extern "C" fn(StatusPtr)) => c"snd_pcm_status_free",
    status: (unsafe extern "C" fn(PcmPtr, StatusPtr) -> c_int) => c"snd_pcm_status",
    status_state: (unsafe extern "C" fn(StatusPtr) -> c_int) => c"snd_pcm_status_get_state",
    status_delay: (unsafe extern "C" fn(StatusPtr) -> c_long) => c"snd_pcm_status_get_delay",
    status_timestamp: (unsafe extern "C" fn(StatusPtr, *mut libc::timespec)) => c"snd_pcm_status_get_htstamp",
    start: (unsafe extern "C" fn(PcmPtr) -> c_int) => c"snd_pcm_start",
    read: (unsafe extern "C" fn(PcmPtr, *mut c_void, c_ulong) -> c_long) => c"snd_pcm_readi",
    status_available: (unsafe extern "C" fn(StatusPtr) -> c_ulong) => c"snd_pcm_status_get_avail",
    write: (unsafe extern "C" fn(PcmPtr, *const c_void, c_ulong) -> c_long) => c"snd_pcm_writei",
}

impl AlsaApi {
    pub(super) fn prepare(
        path: &Path,
        expected_sha256: [u8; 32],
    ) -> Result<Self, NativeAlsaRefusal> {
        const MAXIMUM_LIBRARY_BYTES: u64 = 8 * 1024 * 1024;
        if !path.is_absolute() {
            return Err(NativeAlsaRefusal::UncheckedLibrary);
        }
        let file = std::fs::File::open(path).map_err(|_| NativeAlsaRefusal::LibraryUnavailable)?;
        let meta = file
            .metadata()
            .map_err(|_| NativeAlsaRefusal::LibraryUnavailable)?;
        if !meta.is_file()
            || meta.len() == 0
            || meta.len() > MAXIMUM_LIBRARY_BYTES
            || meta.uid() != 0
            || meta.mode() & 0o022 != 0
        {
            return Err(NativeAlsaRefusal::UncheckedLibrary);
        }

        let mut input = (&file).take(MAXIMUM_LIBRARY_BYTES + 1);
        let mut bytes = [0; 8192];
        let mut digest = Sha256::new();
        let mut count = 0_u64;
        loop {
            let got = input
                .read(&mut bytes)
                .map_err(|_| NativeAlsaRefusal::LibraryUnavailable)?;
            if got == 0 {
                break;
            }
            count += got as u64;
            digest.update(&bytes[..got]);
        }
        if count != meta.len() || <[u8; 32]>::from(digest.finalize()) != expected_sha256 {
            return Err(NativeAlsaRefusal::LibraryIdentityMismatch);
        }
        // Keep the verified root-owned inode open across dynamic loading.
        let descriptor = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(|_| NativeAlsaRefusal::UncheckedLibrary)?;
        let handle =
            unsafe { libc::dlopen(descriptor.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        let handle = NonNull::new(handle).ok_or(NativeAlsaRefusal::LibraryUnavailable)?;
        // Keep the loader pathname bound to this inode until dlclose. A
        // second checked library must never reuse this live descriptor name.
        Self::load(Library {
            handle,
            _descriptor: file,
        })
    }
}
