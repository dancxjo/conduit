//! Nonwaiting selected native ALSA playback.
use super::super::{discover_alsa_playback, HostedPlaybackSelection, SAMPLE_RATE_HZ};
use super::{
    api::AlsaApi,
    device::{NativePcmDevice, PcmDirection, PcmParameters},
    NativeAlsaPosition, NativeAlsaRefusal, NativeAlsaWrite,
};
use std::{ffi::CString, path::Path};

const START_FRAMES: libc::c_ulong = 12_000;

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
    device: NativePcmDevice<'a>,
    accepted_frames: u64,
}

impl<'a> NativeAlsaPlayback<'a> {
    fn open(api: &'a AlsaApi, target: &CString) -> Result<Self, NativeAlsaRefusal> {
        Ok(Self {
            device: NativePcmDevice::open(
                api,
                target,
                PcmParameters {
                    direction: PcmDirection::Playback,
                    channels: 2,
                    rate: SAMPLE_RATE_HZ,
                    resample: false,
                    start_frames: START_FRAMES,
                    buffer_micros: 450_000,
                },
            )?,
            accepted_frames: 0,
        })
    }

    /// Supply at most one admitted stereo block without waiting for capacity.
    /// The caller keeps the unaccepted suffix and retains only the accepted PCM.
    pub fn poll_write(
        &mut self,
        samples: &[[i16; 2]],
    ) -> Result<NativeAlsaWrite, NativeAlsaRefusal> {
        self.device
            .check_extent(samples.len(), self.accepted_frames)?;
        // The selected PCM profile is interleaved signed 16-bit little-endian stereo.
        let result = unsafe {
            (self.device.api.write)(
                self.device.pcm,
                samples.as_ptr().cast(),
                samples.len() as libc::c_ulong,
            )
        };
        let accepted = self.device.count_frames(result, samples.len())?;
        if accepted == 0 {
            return Ok(NativeAlsaWrite::Pending);
        }
        self.accepted_frames += accepted as u64;
        Ok(NativeAlsaWrite::Accepted(accepted))
    }

    /// A sampled cursor candidate, separate from write acceptance.
    pub fn poll_position(&mut self) -> Result<Option<NativeAlsaPosition>, NativeAlsaRefusal> {
        let Some(observed) = self.device.poll_status()? else {
            return Ok(None);
        };
        let frame = self
            .accepted_frames
            .checked_sub(observed.buffered_frames)
            .ok_or(NativeAlsaRefusal::InvalidPosition)?;
        Ok(Some(NativeAlsaPosition {
            device_frame: frame,
            monotonic_ns: observed.monotonic_ns,
        }))
    }
}
