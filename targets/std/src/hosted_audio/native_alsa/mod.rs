//! Prepared direct Linux ALSA writer with device observations distinct from writes.

mod api;
use api::{AlsaApi, PcmPtr, SoftwarePtr, StatusPtr};
use std::{ffi::CString, path::Path, ptr};

use super::{discover_alsa_playback, HostedPlaybackSelection, SAMPLE_RATE_HZ};

const MAXIMUM_WRITE_FRAMES: usize = 2048;
const START_FRAMES: libc::c_ulong = 12_000;
const NATIVE_BUFFER_MICROS: u32 = 450_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeAlsaRefusal {
    UncheckedLibrary,
    LibraryUnavailable,
    LibraryIdentityMismatch,
    MissingSymbol,
    StaleSelection,
    InvalidExtent,
    InvalidPosition,
    DeviceError(i64),
    Underrun,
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

/// This snapshot is a position candidate rather than a qualification. ALSA
/// may return the same timestamp with a changed delay between hardware updates.
pub struct PreparedNativeAlsaPlayback {
    api: AlsaApi,
    target: CString,
    selection: HostedPlaybackSelection,
}

impl PreparedNativeAlsaPlayback {
    /// Prepare an explicitly selected physical endpoint and root-owned
    /// installed library. Only a selected Host Call may subsequently open it.
    pub fn prepare(
        selection: HostedPlaybackSelection,
        library_path: &Path,
        library_sha256: [u8; 32],
    ) -> Result<Self, NativeAlsaRefusal> {
        let target =
            CString::new(selection.alsa_target()).map_err(|_| NativeAlsaRefusal::StaleSelection)?;
        Ok(Self {
            api: AlsaApi::prepare(library_path, library_sha256)?,
            target,
            selection,
        })
    }

    /// Verify the prepared device is still current before acquiring its handle.
    /// Opening and status allocation happen in bounded Host preparation; the
    /// regular write and position methods use only these prepared handles.
    pub fn open_selected(&self) -> Result<NativeAlsaPlayback<'_>, NativeAlsaRefusal> {
        let available = discover_alsa_playback().map_err(|_| NativeAlsaRefusal::ProviderLost)?;
        if !available.contains(&self.selection.observation) {
            return Err(NativeAlsaRefusal::StaleSelection);
        }
        NativeAlsaPlayback::open(&self.api, &self.target)
    }
}

pub struct NativeAlsaPlayback<'a> {
    api: &'a AlsaApi,
    pcm: PcmPtr,
    status: StatusPtr,
    accepted_frames: u64,
}

impl<'a> NativeAlsaPlayback<'a> {
    fn open(api: &'a AlsaApi, target: &CString) -> Result<Self, NativeAlsaRefusal> {
        const PLAYBACK: i32 = 0;
        const NONBLOCK: i32 = 1;
        const S16_LE: i32 = 2;
        const INTERLEAVED: i32 = 3;
        const ENABLE_TIMESTAMP: i32 = 1;
        const MONOTONIC_TIMESTAMP: i32 = 1;

        let mut native = Self {
            api,
            pcm: ptr::null_mut(),
            status: ptr::null_mut(),
            accepted_frames: 0,
        };
        // The ALSA parameter and status objects are prepared before any PCM write.
        unsafe {
            check((api.open)(&mut native.pcm, target.as_ptr(), PLAYBACK, NONBLOCK) as i64)?;
            check((api.set_params)(
                native.pcm,
                S16_LE,
                INTERLEAVED,
                2,
                SAMPLE_RATE_HZ,
                0,
                NATIVE_BUFFER_MICROS,
            ) as i64)?;
            let mut software: SoftwarePtr = ptr::null_mut();
            check((api.software_malloc)(&mut software) as i64)?;
            let configured = (|| {
                check((api.software_current)(native.pcm, software) as i64)?;
                check((api.set_timestamp_mode)(native.pcm, software, ENABLE_TIMESTAMP) as i64)?;
                check((api.set_timestamp_type)(native.pcm, software, MONOTONIC_TIMESTAMP) as i64)?;
                check((api.set_start_threshold)(native.pcm, software, START_FRAMES) as i64)?;
                check((api.set_software)(native.pcm, software) as i64)
            })();
            (api.software_free)(software);
            configured?;
            check((api.status_malloc)(&mut native.status) as i64)?;
        }
        Ok(native)
    }

    /// Supply at most one admitted block. No blocking retry or credit for an
    /// unaccepted suffix. Use the same immutable samples for reference custody.
    pub fn poll_write(
        &mut self,
        samples: &[[i16; 2]],
    ) -> Result<NativeAlsaWrite, NativeAlsaRefusal> {
        if samples.is_empty()
            || samples.len() > MAXIMUM_WRITE_FRAMES
            || self
                .accepted_frames
                .checked_add(samples.len() as u64)
                .is_none()
        {
            return Err(NativeAlsaRefusal::InvalidExtent);
        }
        let accepted = unsafe {
            (self.api.write)(
                self.pcm,
                samples.as_ptr().cast(),
                samples.len() as libc::c_ulong,
            )
        } as i64;
        if accepted == -(libc::EAGAIN as i64) || accepted == 0 {
            return Ok(NativeAlsaWrite::Pending);
        }
        check(accepted)?;
        let accepted = usize::try_from(accepted).map_err(|_| NativeAlsaRefusal::InvalidExtent)?;
        if accepted > samples.len() {
            return Err(NativeAlsaRefusal::InvalidExtent);
        }
        self.accepted_frames += accepted as u64;
        Ok(NativeAlsaWrite::Accepted(accepted))
    }

    pub fn poll_position(&mut self) -> Result<Option<NativeAlsaPosition>, NativeAlsaRefusal> {
        const PREPARED: i32 = 2;
        const RUNNING: i32 = 3;
        const XRUN: i32 = 4;
        let mut timestamp: libc::timespec = unsafe { std::mem::zeroed() };
        let delay = unsafe {
            check((self.api.status)(self.pcm, self.status) as i64)?;
            match (self.api.status_state)(self.status) {
                PREPARED => return Ok(None),
                XRUN => return Err(NativeAlsaRefusal::Underrun),
                RUNNING => {}
                _ => return Err(NativeAlsaRefusal::ProviderLost),
            }
            (self.api.status_timestamp)(self.status, &mut timestamp);
            (self.api.status_delay)(self.status)
        };
        if timestamp.tv_sec == 0 && timestamp.tv_nsec == 0 {
            return Ok(None);
        }
        let frame = u64::try_from(delay)
            .ok()
            .and_then(|delay| self.accepted_frames.checked_sub(delay))
            .ok_or(NativeAlsaRefusal::InvalidPosition)?;
        let seconds =
            u64::try_from(timestamp.tv_sec).map_err(|_| NativeAlsaRefusal::InvalidPosition)?;
        let nanoseconds =
            u64::try_from(timestamp.tv_nsec).map_err(|_| NativeAlsaRefusal::InvalidPosition)?;
        if nanoseconds >= 1_000_000_000 {
            return Err(NativeAlsaRefusal::InvalidPosition);
        }
        let monotonic_ns = seconds
            .checked_mul(1_000_000_000)
            .and_then(|base| base.checked_add(nanoseconds))
            .ok_or(NativeAlsaRefusal::InvalidPosition)?;
        Ok(Some(NativeAlsaPosition {
            device_frame: frame,
            monotonic_ns,
        }))
    }
}

impl Drop for NativeAlsaPlayback<'_> {
    fn drop(&mut self) {
        // No implicit drain, replay or provider substitution on loss or cancellation.
        unsafe {
            if !self.pcm.is_null() {
                (self.api.drop_pcm)(self.pcm);
                (self.api.close)(self.pcm);
            }
            if !self.status.is_null() {
                (self.api.status_free)(self.status);
            }
        }
    }
}

fn check(result: i64) -> Result<(), NativeAlsaRefusal> {
    match result {
        value if value >= 0 => Ok(()),
        value if value == -(libc::EPIPE as i64) => Err(NativeAlsaRefusal::Underrun),
        error => Err(NativeAlsaRefusal::DeviceError(error)),
    }
}
