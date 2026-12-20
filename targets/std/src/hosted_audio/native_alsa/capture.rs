//! Selected native mono capture with independent ALSA position evidence.

use super::{
    device::{NativePcmDevice, PcmDirection, PcmParameters},
    NativeAlsaEndpointIdentity, NativeAlsaPosition, NativeAlsaRefusal, PreparedNativeAlsaLibrary,
};
use crate::hosted_microphone::{
    AlsaMicrophoneDiscovery, AlsaMicrophoneFormat, AlsaMicrophoneObservation, SAMPLE_RATE_HZ,
};
use std::{ffi::CString, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeAlsaRead {
    Pending,
    Captured { first_frame: u64, frames: usize },
}

pub struct PreparedNativeAlsaCapture {
    library: PreparedNativeAlsaLibrary,
    target: CString,
    discovery: AlsaMicrophoneDiscovery,
    selection: AlsaMicrophoneObservation,
    format: AlsaMicrophoneFormat,
}

impl PreparedNativeAlsaCapture {
    pub fn prepare(
        identity: NativeAlsaEndpointIdentity<'_>,
        discovery_executable: &Path,
        discovery_sha256: &str,
        format: AlsaMicrophoneFormat,
        library: &PreparedNativeAlsaLibrary,
    ) -> Result<Self, NativeAlsaRefusal> {
        if !discovery_executable.is_absolute() {
            return Err(NativeAlsaRefusal::DiscoveryIdentityMismatch);
        }
        let discovery =
            AlsaMicrophoneDiscovery::inspect_reviewed(discovery_executable, discovery_sha256)
                .map_err(discovery_refusal)?;
        let selection = identity
            .select(discovery.observations.iter(), |row| {
                (&row.card_id, row.device, &row.base_identity)
            })?
            .clone();
        let target = CString::new(format!(
            "{}:CARD={},DEV={}",
            format.device_prefix(),
            selection.card_id,
            selection.device,
        ))
        .map_err(|_| NativeAlsaRefusal::StaleSelection)?;
        Ok(Self {
            library: library.clone(),
            target,
            discovery,
            selection,
            format,
        })
    }

    /// Revalidate existing selected metadata, then open a prepared capture
    /// handle. Only the caller's selected capture operation may start it.
    pub fn open_selected(&self) -> Result<NativeAlsaCapture<'_>, NativeAlsaRefusal> {
        let current = self.discovery.refresh().map_err(discovery_refusal)?;
        let identity = NativeAlsaEndpointIdentity {
            card_id: &self.selection.card_id,
            device: self.selection.device,
            base_identity: &self.selection.base_identity,
        };
        let observed = identity.select(current.observations.iter(), |row| {
            (&row.card_id, row.device, &row.base_identity)
        })?;
        if observed != &self.selection {
            return Err(NativeAlsaRefusal::StaleSelection);
        }
        let device = NativePcmDevice::open(
            &self.library.0,
            &self.target,
            PcmParameters {
                direction: PcmDirection::Capture,
                channels: 1,
                rate: SAMPLE_RATE_HZ,
                resample: self.format == AlsaMicrophoneFormat::AlsaPlug,
                start_frames: 1,
                buffer_micros: 160_000,
            },
        )?;
        Ok(NativeAlsaCapture {
            device,
            read_frames: 0,
            started: false,
        })
    }
}

fn discovery_refusal(error: crate::hosted_microphone::MicrophoneFailure) -> NativeAlsaRefusal {
    match error {
        crate::hosted_microphone::MicrophoneFailure::SelectionDrift => {
            NativeAlsaRefusal::DiscoveryIdentityMismatch
        }
        _ => NativeAlsaRefusal::ProviderLost,
    }
}

pub struct NativeAlsaCapture<'a> {
    device: NativePcmDevice<'a>,
    read_frames: u64,
    started: bool,
}

impl NativeAlsaCapture<'_> {
    pub fn start(&mut self) -> Result<(), NativeAlsaRefusal> {
        if self.started {
            return Err(NativeAlsaRefusal::InvalidLifecycle);
        }
        self.device.start_capture()?;
        self.started = true;
        Ok(())
    }

    /// Writes raw capture into already admitted caller storage. This does not
    /// expose playback, perform projection, or attribute the resulting signal.
    pub fn poll_read(&mut self, raw: &mut [i16]) -> Result<NativeAlsaRead, NativeAlsaRefusal> {
        if !self.started {
            return Err(NativeAlsaRefusal::InvalidLifecycle);
        }
        self.device.check_extent(raw.len(), self.read_frames)?;
        // One frame contains one signed 16-bit little-endian microphone sample.
        let result = unsafe {
            (self.device.api.read)(
                self.device.pcm,
                raw.as_mut_ptr().cast(),
                raw.len() as libc::c_ulong,
            )
        };
        let frames = self.device.count_frames(result, raw.len())?;
        if frames == 0 {
            return Ok(NativeAlsaRead::Pending);
        }
        let first_frame = self.read_frames;
        self.read_frames += frames as u64;
        Ok(NativeAlsaRead::Captured {
            first_frame,
            frames,
        })
    }

    /// Captured device position includes frames still waiting to be read.
    pub fn poll_position(&mut self) -> Result<Option<NativeAlsaPosition>, NativeAlsaRefusal> {
        if !self.started {
            return Ok(None);
        }
        let Some(observed) = self.device.poll_status()? else {
            return Ok(None);
        };
        let frame = self
            .read_frames
            .checked_add(observed.buffered_frames)
            .ok_or(NativeAlsaRefusal::InvalidPosition)?;
        Ok(Some(NativeAlsaPosition {
            device_frame: frame,
            monotonic_ns: observed.monotonic_ns,
        }))
    }
}
