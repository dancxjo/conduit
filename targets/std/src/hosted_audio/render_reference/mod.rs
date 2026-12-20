//! Exact bounded custody of submitted PCM and separately observed device progress.

use conduit_audio::PcmPositionObservation;
use conduit_core::{MonotonicClockIdentity, TemporalScale};

/// Maximum in-flight reference storage. The caller admits the actual extent.
pub const MAXIMUM_RENDER_REFERENCE_FRAMES: usize = super::SAMPLE_RATE_HZ as usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderReferenceRefusal {
    InvalidExtent,
    InvalidStream,
    WrongClock,
    WrongRate,
    OutOfOrder,
    Full,
    Unobserved,
    Retired,
    CursorRegressed,
    BeyondAccepted,
    Lost,
}

/// One exact native 48 kHz stereo stream. Backpressure and retirement are
/// explicit. Construction borrows already-admitted storage and a clock basis.
pub struct PlaybackRenderReference<'a> {
    storage: &'a mut [[i16; 2]],
    clock: &'a MonotonicClockIdentity,
    stream: u64,
    retained_start: u64,
    accepted_end: u64,
    observed_end: u64,
    last_observation_ns: Option<u64>,
    lost: bool,
}

/// Reserves capacity before a provider write. Retains the immutable samples
/// given to the caller, so a successful short write credits only its prefix.
pub struct ReservedRenderWrite<'buffer, 'samples, 'admission> {
    buffer: &'buffer mut PlaybackRenderReference<'admission>,
    samples: &'samples [[i16; 2]],
}

impl<'admission> PlaybackRenderReference<'admission> {
    pub fn new(
        storage: &'admission mut [[i16; 2]],
        clock: &'admission MonotonicClockIdentity,
        stream: u64,
        first_frame: u64,
    ) -> Result<Self, RenderReferenceRefusal> {
        use RenderReferenceRefusal as Refusal;
        if storage.is_empty() || storage.len() > MAXIMUM_RENDER_REFERENCE_FRAMES {
            return Err(Refusal::InvalidExtent);
        }
        if stream == 0 {
            return Err(Refusal::InvalidStream);
        }
        if clock.scale() != TemporalScale::Nanoseconds || clock.validate().is_err() {
            return Err(Refusal::WrongClock);
        }
        Ok(Self {
            storage,
            clock,
            stream,
            retained_start: first_frame,
            accepted_end: first_frame,
            observed_end: first_frame,
            last_observation_ns: None,
            lost: false,
        })
    }

    pub fn reserve<'buffer, 'samples>(
        &'buffer mut self,
        first_frame: u64,
        samples: &'samples [[i16; 2]],
    ) -> Result<ReservedRenderWrite<'buffer, 'samples, 'admission>, RenderReferenceRefusal> {
        use RenderReferenceRefusal as Refusal;
        if self.lost {
            return Err(Refusal::Lost);
        }
        if first_frame != self.accepted_end {
            return Err(Refusal::OutOfOrder);
        }
        if samples.is_empty() || samples.len() > self.storage.len() {
            return Err(Refusal::InvalidExtent);
        }
        let end = first_frame
            .checked_add(samples.len() as u64)
            .ok_or(Refusal::InvalidExtent)?;
        if end - self.retained_start > self.storage.len() as u64 {
            return Err(Refusal::Full);
        }
        Ok(ReservedRenderWrite {
            buffer: self,
            samples,
        })
    }

    /// Accept a qualified exclusive device cursor. Subprocess pipe writes,
    /// stale device status and an audio drain receipt cannot provide this
    /// position observation.
    pub fn observe_progress(
        &mut self,
        position: PcmPositionObservation<'_>,
    ) -> Result<(), RenderReferenceRefusal> {
        use RenderReferenceRefusal as Refusal;
        if self.lost {
            return Err(Refusal::Lost);
        }
        if position.stream_clock != self.stream {
            return Err(Refusal::InvalidStream);
        }
        if position.instant.clock() != self.clock {
            return Err(Refusal::WrongClock);
        }
        if position.sample_rate_hz != super::SAMPLE_RATE_HZ {
            return Err(Refusal::WrongRate);
        }
        let timestamp_ns = position.instant.ticks();
        if position.frame < self.observed_end
            || self.last_observation_ns.is_some_and(|previous| {
                timestamp_ns < previous
                    || (timestamp_ns == previous && position.frame != self.observed_end)
            })
        {
            return Err(Refusal::CursorRegressed);
        }
        if position.frame > self.accepted_end {
            return Err(Refusal::BeyondAccepted);
        }
        self.observed_end = position.frame;
        self.last_observation_ns = Some(timestamp_ns);
        Ok(())
    }

    /// A planned consumer names the exact stream whose PCM it expects.
    pub fn copy_observed_for(
        &self,
        stream: u64,
        clock: &MonotonicClockIdentity,
        first_frame: u64,
        output: &mut [[i16; 2]],
    ) -> Result<(), RenderReferenceRefusal> {
        if clock != self.clock {
            return Err(RenderReferenceRefusal::WrongClock);
        }
        if stream != self.stream {
            return Err(RenderReferenceRefusal::InvalidStream);
        }
        self.copy_observed(first_frame, output)
    }

    /// Copy the exact already-observed interval into another planned stage.
    /// A refusal leaves the destination and the retained interval unchanged.
    pub fn copy_observed(
        &self,
        first_frame: u64,
        output: &mut [[i16; 2]],
    ) -> Result<(), RenderReferenceRefusal> {
        use RenderReferenceRefusal as Refusal;
        if self.lost {
            return Err(Refusal::Lost);
        }
        if output.is_empty() || output.len() > self.storage.len() {
            return Err(Refusal::InvalidExtent);
        }
        if first_frame < self.retained_start {
            return Err(Refusal::Retired);
        }
        let end = first_frame
            .checked_add(output.len() as u64)
            .ok_or(Refusal::InvalidExtent)?;
        if end > self.observed_end {
            return Err(Refusal::Unobserved);
        }
        let capacity = self.storage.len();
        let offset = (first_frame % capacity as u64) as usize;
        let first_count = (capacity - offset).min(output.len());
        let (first, remainder) = output.split_at_mut(first_count);
        first.copy_from_slice(&self.storage[offset..offset + first_count]);
        remainder.copy_from_slice(&self.storage[..remainder.len()]);
        Ok(())
    }

    /// Retire observed frames only after their last planned reference use.
    pub fn retire_before(&mut self, frame: u64) -> Result<(), RenderReferenceRefusal> {
        use RenderReferenceRefusal as Refusal;
        if self.lost {
            return Err(Refusal::Lost);
        }
        if frame < self.retained_start {
            return Err(Refusal::Retired);
        }
        if frame > self.observed_end {
            return Err(Refusal::Unobserved);
        }
        self.retained_start = frame;
        Ok(())
    }

    /// Loss, cancellation or underrun invalidates the reference for this stream.
    pub fn mark_lost(&mut self) {
        self.lost = true;
    }
}

impl ReservedRenderWrite<'_, '_, '_> {
    pub fn samples(&self) -> &[[i16; 2]] {
        self.samples
    }

    pub fn complete(self, accepted_frames: usize) -> Result<(), RenderReferenceRefusal> {
        if accepted_frames == 0 || accepted_frames > self.samples.len() {
            return Err(RenderReferenceRefusal::InvalidExtent);
        }
        let capacity = self.buffer.storage.len();
        let offset = (self.buffer.accepted_end % capacity as u64) as usize;
        let first_count = (capacity - offset).min(accepted_frames);
        let (first, remainder) = self.samples[..accepted_frames].split_at(first_count);
        self.buffer.storage[offset..offset + first_count].copy_from_slice(first);
        self.buffer.storage[..remainder.len()].copy_from_slice(remainder);
        self.buffer.accepted_end += accepted_frames as u64;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
