//! Shared ALSA handle lifetime and status sampling for finite PCM providers.
use super::{
    api::{AlsaApi, PcmPtr, SoftwarePtr, StatusPtr},
    NativeAlsaRefusal,
};
use std::{ffi::CString, ptr};

const MAXIMUM_TRANSFER_FRAMES: usize = 2048;

#[repr(i32)]
#[derive(Clone, Copy)]
pub(super) enum PcmDirection {
    Playback = 0,
    Capture = 1,
}

impl PcmDirection {
    fn xrun(self) -> NativeAlsaRefusal {
        match self {
            Self::Playback => NativeAlsaRefusal::Underrun,
            Self::Capture => NativeAlsaRefusal::Overrun,
        }
    }
}

pub(super) struct PcmParameters {
    pub direction: PcmDirection,
    pub channels: u32,
    pub rate: u32,
    pub resample: bool,
    pub start_frames: libc::c_ulong,
    pub buffer_micros: u32,
}

#[derive(PartialEq, Eq)]
pub(super) enum PcmState {
    Setup,
    Prepared,
    Running,
    Draining,
}

pub(super) struct NativeStatus {
    pub buffered_frames: u64,
    pub monotonic_ns: u64,
}

pub(super) struct NativePcmDevice<'a> {
    pub api: &'a AlsaApi,
    pub pcm: PcmPtr,
    status: StatusPtr,
    direction: PcmDirection,
}

impl<'a> NativePcmDevice<'a> {
    pub fn open(
        api: &'a AlsaApi,
        target: &CString,
        parameters: PcmParameters,
    ) -> Result<Self, NativeAlsaRefusal> {
        const NONBLOCK: i32 = 1;
        const S16_LE: i32 = 2;
        const INTERLEAVED: i32 = 3;
        const ENABLE_TIMESTAMP: i32 = 1;
        const MONOTONIC_TIMESTAMP: i32 = 1;

        let mut native = Self {
            api,
            pcm: ptr::null_mut(),
            status: ptr::null_mut(),
            direction: parameters.direction,
        };
        // Prepare all native parameter/status objects before crossing the
        // ordinary read or write path. Drop closes partially prepared handles.
        unsafe {
            let opened = (api.open)(
                &mut native.pcm,
                target.as_ptr(),
                parameters.direction as i32,
                NONBLOCK,
            );
            native.check(opened as i64)?;
            native.check((api.set_params)(
                native.pcm,
                S16_LE,
                INTERLEAVED,
                parameters.channels,
                parameters.rate,
                i32::from(parameters.resample),
                parameters.buffer_micros,
            ) as i64)?;
            let mut software: SoftwarePtr = ptr::null_mut();
            native.check((api.software_malloc)(&mut software) as i64)?;
            let configured = (|| {
                native.check((api.software_current)(native.pcm, software) as i64)?;
                native.check(
                    (api.set_timestamp_mode)(native.pcm, software, ENABLE_TIMESTAMP) as i64,
                )?;
                native.check(
                    (api.set_timestamp_type)(native.pcm, software, MONOTONIC_TIMESTAMP) as i64,
                )?;
                native.check((api.set_start_threshold)(
                    native.pcm,
                    software,
                    parameters.start_frames,
                ) as i64)?;
                native.check((api.set_software)(native.pcm, software) as i64)
            })();
            (api.software_free)(software);
            configured?;
            let prepared = (api.status_malloc)(&mut native.status);
            native.check(prepared as i64)?;
        }
        Ok(native)
    }

    pub fn start_capture(&mut self) -> Result<(), NativeAlsaRefusal> {
        // Only the capture Back explicitly starts its prepared PCM handle.
        self.check(unsafe { (self.api.start)(self.pcm) } as i64)
    }

    pub fn check_extent(&self, count: usize, prior: u64) -> Result<(), NativeAlsaRefusal> {
        if count == 0
            || count > MAXIMUM_TRANSFER_FRAMES
            || prior.checked_add(count as u64).is_none()
        {
            return Err(NativeAlsaRefusal::InvalidExtent);
        }
        Ok(())
    }

    pub fn count_frames(
        &self,
        result: libc::c_long,
        maximum: usize,
    ) -> Result<usize, NativeAlsaRefusal> {
        let result = result as i64;
        if result == -(libc::EAGAIN as i64) {
            return Ok(0);
        }
        self.check(result)?;
        let frames = usize::try_from(result).map_err(|_| NativeAlsaRefusal::InvalidExtent)?;
        if frames > maximum {
            return Err(NativeAlsaRefusal::InvalidExtent);
        }
        Ok(frames)
    }

    pub fn begin_drain(&mut self) -> Result<(), NativeAlsaRefusal> {
        let result = unsafe { (self.api.drain)(self.pcm) } as i64;
        if result == -(libc::EAGAIN as i64) {
            return Ok(());
        }
        self.check(result)
    }

    pub fn state(&mut self) -> Result<PcmState, NativeAlsaRefusal> {
        unsafe {
            self.check((self.api.status)(self.pcm, self.status) as i64)?;
            match (self.api.status_state)(self.status) {
                1 => Ok(PcmState::Setup),
                2 => Ok(PcmState::Prepared),
                3 => Ok(PcmState::Running),
                4 => Err(self.direction.xrun()),
                5 => Ok(PcmState::Draining),
                _ => Err(NativeAlsaRefusal::ProviderLost),
            }
        }
    }

    /// A candidate device snapshot. Timestamp freshness and cadence must be
    /// qualified before passing the cursor to render or raw capture alignment.
    pub fn poll_status(&mut self) -> Result<Option<NativeStatus>, NativeAlsaRefusal> {
        match self.state()? {
            PcmState::Prepared => return Ok(None),
            PcmState::Running => {}
            _ => return Err(NativeAlsaRefusal::ProviderLost),
        }
        let mut timestamp = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let buffered_frames = unsafe {
            (self.api.status_timestamp)(self.status, &mut timestamp);
            match self.direction {
                PcmDirection::Playback => u64::try_from((self.api.status_delay)(self.status))
                    .map_err(|_| NativeAlsaRefusal::InvalidPosition)?,
                PcmDirection::Capture => (self.api.status_available)(self.status),
            }
        };
        if timestamp.tv_sec == 0 && timestamp.tv_nsec == 0 {
            return Ok(None);
        }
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
        Ok(Some(NativeStatus {
            buffered_frames,
            monotonic_ns,
        }))
    }

    fn check(&self, result: i64) -> Result<(), NativeAlsaRefusal> {
        match result {
            value if value >= 0 => Ok(()),
            value if value == -(libc::EPIPE as i64) => Err(self.direction.xrun()),
            error => Err(NativeAlsaRefusal::DeviceError(error)),
        }
    }
}

impl Drop for NativePcmDevice<'_> {
    fn drop(&mut self) {
        // No implicit drain or replay on loss, cancellation or close.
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
