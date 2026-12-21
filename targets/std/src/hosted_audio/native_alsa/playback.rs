//! Nonwaiting selected native ALSA playback.
use super::super::{
    discover_alsa_playback, executable_identity::verify_file, HostedPlaybackSelection,
    SAMPLE_RATE_HZ,
};
use super::{
    api::AlsaApi,
    device::{NativePcmDevice, PcmDirection, PcmParameters, PcmState},
    NativeAlsaEndpointIdentity, NativeAlsaPosition, NativeAlsaRefusal, NativeAlsaWrite,
    PreparedNativeAlsaLibrary,
};
use conduit_core::{BootId, OfferGeneration};
use std::{ffi::CString, path::Path};

const START_FRAMES: libc::c_ulong = 12_000;

pub struct PreparedNativeAlsaPlayback {
    library: PreparedNativeAlsaLibrary,
    target: CString,
    selection: HostedPlaybackSelection,
    discovery_sha256: [u8; 32],
}

impl PreparedNativeAlsaPlayback {
    /// Prepare an explicitly selected physical endpoint and root-owned
    /// installed library. Only a selected Host Call may subsequently open it.
    pub fn prepare(
        identity: NativeAlsaEndpointIdentity<'_>,
        boot: BootId,
        offer_generation: OfferGeneration,
        discovery_sha256: [u8; 32],
        library: &PreparedNativeAlsaLibrary,
    ) -> Result<Self, NativeAlsaRefusal> {
        let observation = identity.select(discover_reviewed(&discovery_sha256)?, |row| {
            (&row.card_id, row.device, &row.base_identity)
        })?;
        let selection =
            HostedPlaybackSelection::from_observation(observation, boot, offer_generation);
        let target =
            CString::new(selection.alsa_target()).map_err(|_| NativeAlsaRefusal::StaleSelection)?;
        Ok(Self {
            library: library.clone(),
            target,
            selection,
            discovery_sha256,
        })
    }

    /// Verify the prepared device is still current before acquiring its handle.
    /// Opening and status allocation happen in bounded Host preparation; the
    /// regular write and position methods use only these prepared handles.
    pub fn open_selected(&self) -> Result<NativeAlsaPlayback<'_>, NativeAlsaRefusal> {
        let selected = &self.selection.observation;
        let identity = NativeAlsaEndpointIdentity {
            card_id: &selected.card_id,
            device: selected.device,
            base_identity: &selected.base_identity,
        };
        let current = identity.select(discover_reviewed(&self.discovery_sha256)?, |row| {
            (&row.card_id, row.device, &row.base_identity)
        })?;
        if &current != selected {
            return Err(NativeAlsaRefusal::StaleSelection);
        }
        NativeAlsaPlayback::open(&self.library.0, &self.target)
    }
}

fn discover_reviewed(
    digest: &[u8; 32],
) -> Result<Vec<super::super::AlsaPlaybackObservation>, NativeAlsaRefusal> {
    let path = Path::new("/usr/bin/aplay");
    verify_file(path, digest).map_err(|_| NativeAlsaRefusal::DiscoveryIdentityMismatch)?;
    let rows = discover_alsa_playback().map_err(|_| NativeAlsaRefusal::ProviderLost)?;
    verify_file(path, digest).map_err(|_| NativeAlsaRefusal::DiscoveryIdentityMismatch)?;
    Ok(rows)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeAlsaDrain {
    Pending,
    Drained { accepted_frames: u64 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlaybackState {
    Writing,
    Draining,
    Drained,
    Failed(NativeAlsaRefusal),
}

pub struct NativeAlsaPlayback<'a> {
    device: NativePcmDevice<'a>,
    accepted_frames: u64,
    state: PlaybackState,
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
            state: PlaybackState::Writing,
        })
    }

    pub(super) fn accepted_frames(&self) -> u64 {
        self.accepted_frames
    }

    /// Supply at most one admitted stereo block without waiting for capacity.
    /// The caller keeps the unaccepted suffix and retains only the accepted PCM.
    pub fn poll_write(
        &mut self,
        samples: &[[i16; 2]],
    ) -> Result<NativeAlsaWrite, NativeAlsaRefusal> {
        if self.state != PlaybackState::Writing {
            return Err(NativeAlsaRefusal::InvalidLifecycle);
        }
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
        let accepted = self
            .device
            .count_frames(result, samples.len())
            .inspect_err(|error| {
                self.state = PlaybackState::Failed(*error);
            })?;
        if accepted == 0 {
            return Ok(NativeAlsaWrite::Pending);
        }
        self.accepted_frames += accepted as u64;
        Ok(NativeAlsaWrite::Accepted(accepted))
    }

    /// A sampled cursor candidate, separate from write acceptance.
    pub fn poll_position(&mut self) -> Result<Option<NativeAlsaPosition>, NativeAlsaRefusal> {
        // ALSA may add drain padding. Device positions from that interval
        // cannot establish exact render-reference custody.
        match self.state {
            PlaybackState::Writing => {}
            PlaybackState::Failed(error) => return Err(error),
            _ => return Ok(None),
        }
        let Some(observed) = self.device.poll_status().inspect_err(|error| {
            self.state = PlaybackState::Failed(*error);
        })?
        else {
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

    /// End the input and advance at most one nonblocking drain step.
    /// A drain certifies extent only. It does not add a timestamped cursor.
    pub fn poll_drain(&mut self) -> Result<NativeAlsaDrain, NativeAlsaRefusal> {
        self.advance_drain().inspect_err(|error| {
            self.state = PlaybackState::Failed(*error);
        })
    }

    fn advance_drain(&mut self) -> Result<NativeAlsaDrain, NativeAlsaRefusal> {
        match self.state {
            PlaybackState::Writing if self.accepted_frames == 0 => {}
            PlaybackState::Writing => {
                match self.device.state()? {
                    PcmState::Prepared | PcmState::Running => {}
                    _ => return Err(NativeAlsaRefusal::ProviderLost),
                }
                self.device.begin_drain()?;
                // The ioctl can normalize a late XRUN to SETUP. Require an
                // observed DRAINING state before trusting subsequent SETUP.
                if self.device.state()? != PcmState::Draining {
                    return Err(NativeAlsaRefusal::UnconfirmedDrain);
                }
                self.state = PlaybackState::Draining;
                return Ok(NativeAlsaDrain::Pending);
            }
            PlaybackState::Draining => match self.device.state()? {
                PcmState::Draining => return Ok(NativeAlsaDrain::Pending),
                PcmState::Setup => {}
                _ => return Err(NativeAlsaRefusal::ProviderLost),
            },
            PlaybackState::Drained => {}
            PlaybackState::Failed(error) => return Err(error),
        }
        self.state = PlaybackState::Drained;
        Ok(NativeAlsaDrain::Drained {
            accepted_frames: self.accepted_frames,
        })
    }
}
