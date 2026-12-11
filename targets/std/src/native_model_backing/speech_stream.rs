//! Committed speech segments and continuation calls over a prepared Ryan session.

use super::{
    speech_frontend::RyanSpeechFrontend, speech_tokens::TOKEN_LIMIT, NativeBackingRefusal,
    PreparedNativeSpeech,
};
use conduit_audio::{PcmFrameHeader, PcmReplyEvent, PCM_FRAME_HEADER_ENCODED_LEN};
use conduit_core::PlannedGear;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub enum RyanStreamFailure {
    InvalidInput,
    InvalidLimits,
    Cancelled,
    TimedOut,
    SegmentLimit,
    ReplyLimit,
    FrameLimit,
    Provider(NativeBackingRefusal),
}

impl From<NativeBackingRefusal> for RyanStreamFailure {
    fn from(error: NativeBackingRefusal) -> Self {
        Self::Provider(error)
    }
}

pub struct PreparedRyanStream {
    frontend: SpeechFrontend,
    worker: PreparedNativeSpeech,
    identity: Option<[u8; 32]>,
    segments: u32,
    frames: u64,
    maximum_segments: u32,
    maximum_frames: u64,
    timeout: Duration,
    pending: Option<PcmFrameHeader>,
    pending_synthesis: Option<PendingSynthesis>,
    next_reply: u64,
    maximum_replies: u64,
    block: [u8; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize],
}

struct PendingSynthesis {
    deadline: Instant,
    identity: [u8; 32],
    synthesizing: bool,
}

enum SpeechFrontend {
    Reference(RyanSpeechFrontend),
    Funded(super::supervisor::phonemizer::PreparedPhonemizer),
}

impl PreparedRyanStream {
    pub fn prepare(
        frontend: RyanSpeechFrontend,
        worker: PreparedNativeSpeech,
        placement: &PlannedGear,
        timeout: Duration,
    ) -> Result<Self, RyanStreamFailure> {
        Self::prepare_with_frontend(
            SpeechFrontend::Reference(frontend),
            worker,
            placement,
            timeout,
        )
    }

    pub(super) fn prepare_with_phonemizer(
        frontend: super::supervisor::phonemizer::PreparedPhonemizer,
        worker: PreparedNativeSpeech,
        placement: &PlannedGear,
        timeout: Duration,
    ) -> Result<Self, RyanStreamFailure> {
        Self::prepare_with_frontend(SpeechFrontend::Funded(frontend), worker, placement, timeout)
    }

    fn prepare_with_frontend(
        frontend: SpeechFrontend,
        mut worker: PreparedNativeSpeech,
        placement: &PlannedGear,
        timeout: Duration,
    ) -> Result<Self, RyanStreamFailure> {
        if timeout.is_zero()
            || !matches!(
                placement.kind_contract_revision.as_str(),
                "conduit.speech/synthesize-stream@3" | "conduit.speech/synthesize-reply-events@2"
            )
        {
            return Err(RyanStreamFailure::InvalidLimits);
        }
        let limits =
            crate::hosted_speech_synthesis::streaming::StreamLimits::from_placement(placement)
                .map_err(|_| RyanStreamFailure::InvalidLimits)?;
        if placement.implementation_id.as_str()
            == conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION
        {
            worker.select_reply_block_frames()?;
        }
        Ok(Self {
            frontend,
            worker,
            identity: None,
            segments: 0,
            frames: 0,
            maximum_segments: limits.maximum_segments,
            maximum_frames: (u64::from(limits.maximum_bytes) / 2)
                .min(u64::from(limits.maximum_millis) * 22_050 / 1_000),
            timeout,
            pending: None,
            pending_synthesis: None,
            next_reply: 0,
            maximum_replies: u64::from(limits.maximum_replies),
            block: [0; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize],
        })
    }

    pub(crate) fn retire(&mut self) -> Result<(), String> {
        let speech = self.worker.unload();
        let phonemes = match &mut self.frontend {
            SpeechFrontend::Reference(_) => Ok(()),
            SpeechFrontend::Funded(worker) => worker.retire(),
        };
        speech
            .and(phonemes)
            .map_err(|error| format!("retire Ryan stream: {error:?}"))
    }

    /// A continuation is issued by the speech Back after the previous PCM
    /// block is accepted on its output cord.
    #[cfg(test)]
    pub(crate) fn has_pending_pcm(&self) -> bool {
        self.pending.is_some()
    }

    pub fn next(
        &mut self,
        input: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<&[u8]>, RyanStreamFailure> {
        let result = self.advance(input, cancelled);
        match result {
            Ok(length) => Ok(length.map(|length| &self.block[..length])),
            Err(error) => {
                let _ = self.retire();
                Err(error)
            }
        }
    }

    /// Consume one reply event between acknowledged PCM blocks. Continuation
    /// calls for a returned block still use the admitted one-byte marker.
    pub fn next_reply_event(
        &mut self,
        event: conduit_tongues::CommittedReplySpeech,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<&[u8]>, RyanStreamFailure> {
        match self.advance_reply(event, cancelled) {
            Ok(length) => Ok(length.map(|length| &self.block[..length])),
            Err(error) => {
                let _ = self.retire();
                Err(error)
            }
        }
    }

    /// Accept a bounded reply event or an acknowledgement continuation.
    pub fn next_encoded_reply_event(
        &mut self,
        input: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<&[u8]>, RyanStreamFailure> {
        if input == [0] && self.pending.is_some() {
            return self.next(input, cancelled);
        }
        match conduit_tongues::CommittedReplySpeech::decode(input) {
            Ok(event) => self.next_reply_event(event, cancelled),
            Err(_) => {
                let _ = self.retire();
                Err(RyanStreamFailure::InvalidInput)
            }
        }
    }

    /// Preserve completion on the ordered audio Flow after preceding PCM is acknowledged.
    pub fn next_pcm_reply_event(
        &mut self,
        input: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<PcmReplyEvent<'_>>, RyanStreamFailure> {
        use conduit_tongues::CommittedReplySpeech;
        let reply = self.next_reply;
        let result = if input == [0] && self.pending.is_some() {
            let next = self.advance(input, cancelled);
            if matches!(next, Ok(None)) {
                self.observe_reply_progress("segment-pcm-acknowledged", self.segments.saturating_sub(1));
            }
            next.map(|length| length.map(|length| (length, false)))
        } else {
            CommittedReplySpeech::decode(input)
                .map_err(|_| RyanStreamFailure::InvalidInput)
                .and_then(|event| {
                    let completed = matches!(event, CommittedReplySpeech::Completed { .. });
                    self.advance_reply(event, cancelled).map(|length| {
                        if completed {
                            Some((0, true))
                        } else {
                            length.map(|length| (length, false))
                        }
                    })
                })
        };
        match result {
            Ok(Some((_, true))) => {
                if let Ok(stamp) =
                    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                {
                    eprintln!("conduit-proof playback-end stage=ryan-produced-completion reply={reply} epoch_ns={}", stamp.as_nanos());
                }
                Ok(Some(PcmReplyEvent::Completed { reply }))
            }
            Ok(Some((length, false))) => Ok(Some(PcmReplyEvent::Frame {
                reply,
                encoded: &self.block[..length],
            })),
            Ok(None) => Ok(None),
            Err(error) => {
                let _ = self.retire();
                Err(error)
            }
        }
    }

    /// Start native waveform work for a reply segment. Continuations and
    /// completion events still use their ordinary immediate path.
    pub(crate) fn dispatch_reply_segment(
        &mut self,
        input: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<bool, RyanStreamFailure> {
        if input == [0] {
            return Ok(false);
        }
        let event = conduit_tongues::CommittedReplySpeech::decode(input)
            .map_err(|_| RyanStreamFailure::InvalidInput)?;
        let conduit_tongues::CommittedReplySpeech::Segment { reply, segment } = event else {
            return Ok(false);
        };
        if self.pending.is_some() || self.pending_synthesis.is_some() || reply != self.next_reply {
            return Err(RyanStreamFailure::InvalidInput);
        }
        if self.next_reply >= self.maximum_replies {
            return Err(RyanStreamFailure::ReplyLimit);
        }
        self.observe_reply_progress("segment-dispatch", segment.sequence);
        self.pending_synthesis = Some(self.launch_segment(&segment, &cancelled)?);
        Ok(true)
    }

    pub(crate) fn poll_reply_segment(
        &mut self,
        cancelled: impl Fn() -> bool,
    ) -> Option<Result<PcmReplyEvent<'_>, RyanStreamFailure>> {
        let mut work = self.pending_synthesis.take()?;
        match self.poll_segment(&mut work, &cancelled) {
            Ok(false) => {
                self.pending_synthesis = Some(work);
                None
            }
            Ok(true) => Some(self.write_prepared_block().and_then(|length| {
                if self.segments == 1 && length.is_some() {
                    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
                    if let Ok(stamp) = stamp {
                        eprintln!(
                            "conduit-proof stream-order stage=ryan-first-pcm reply={} epoch_ns={}",
                            self.next_reply,
                            stamp.as_nanos()
                        );
                    }
                }
                let length = length.ok_or(RyanStreamFailure::InvalidInput)?;
                self.observe_reply_progress("segment-first-pcm", self.segments.saturating_sub(1));
                Ok(PcmReplyEvent::Frame {
                    reply: self.next_reply,
                    encoded: &self.block[..length],
                })
            })),
            Err(error) => Some(Err(error)),
        }
    }

    fn advance_reply(
        &mut self,
        event: conduit_tongues::CommittedReplySpeech,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<usize>, RyanStreamFailure> {
        use conduit_tongues::CommittedReplySpeech;
        if cancelled() {
            return Err(RyanStreamFailure::Cancelled);
        }
        if self.pending.is_some() {
            return Err(RyanStreamFailure::InvalidInput);
        }
        if self.next_reply >= self.maximum_replies {
            return Err(RyanStreamFailure::ReplyLimit);
        }
        match event {
            CommittedReplySpeech::Segment { reply, segment } if reply == self.next_reply => {
                self.begin_decoded_segment(&segment, cancelled)?;
                self.write_prepared_block()
            }
            CommittedReplySpeech::Completed { reply } if reply == self.next_reply => {
                let next = reply
                    .checked_add(1)
                    .ok_or(RyanStreamFailure::InvalidInput)?;
                let maximum_reply_bytes = u32::try_from(self.maximum_frames * 2)
                    .map_err(|_| RyanStreamFailure::InvalidLimits)?;
                self.observe_reply_progress("reply-reset-requested", self.segments);
                self.worker.begin_reply(maximum_reply_bytes)?;
                self.next_reply = next;
                self.segments = 0;
                self.frames = 0;
                self.identity = None;
                Ok(None)
            }
            _ => Err(RyanStreamFailure::InvalidInput),
        }
    }

    fn observe_reply_progress(&self, stage: &str, segment: u32) {
        if let Ok(stamp) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            eprintln!(
                "conduit-proof playback-end stage={stage} reply={} segment={segment} epoch_ns={}",
                self.next_reply,
                stamp.as_nanos()
            );
        }
    }

    fn advance(
        &mut self,
        input: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<usize>, RyanStreamFailure> {
        if cancelled() {
            return Err(RyanStreamFailure::Cancelled);
        }
        if let Some(block) = self.pending.take() {
            if input != [0] {
                return Err(RyanStreamFailure::InvalidInput);
            }
            self.worker.acknowledge_block(block)?;
        } else {
            self.begin_segment(input, &cancelled)?;
        }
        self.write_prepared_block()
    }

    fn write_prepared_block(&mut self) -> Result<Option<usize>, RyanStreamFailure> {
        self.pending = self.worker.write_next(&mut self.block)?;
        Ok(self
            .pending
            .map(|block| PCM_FRAME_HEADER_ENCODED_LEN + block.payload_bytes() as usize))
    }

    fn begin_segment(
        &mut self,
        input: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<(), RyanStreamFailure> {
        let segment = conduit_tongues::decode_speakable_segment(input)
            .map_err(|_| RyanStreamFailure::InvalidInput)?;
        self.begin_decoded_segment(&segment, cancelled)
    }

    fn begin_decoded_segment(
        &mut self,
        segment: &conduit_tongues::SpeakableSegment,
        cancelled: impl Fn() -> bool,
    ) -> Result<(), RyanStreamFailure> {
        let mut work = self.launch_segment(segment, &cancelled)?;
        while !self.poll_segment(&mut work, &cancelled)? {
            std::thread::sleep(Duration::from_micros(100));
        }
        Ok(())
    }

    fn launch_segment(
        &mut self,
        segment: &conduit_tongues::SpeakableSegment,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<PendingSynthesis, RyanStreamFailure> {
        let identity: [u8; 32] = Sha256::digest(segment.stream_identity.as_bytes()).into();
        if segment.sequence != self.segments
            || self.identity.is_some_and(|expected| expected != identity)
        {
            return Err(RyanStreamFailure::InvalidInput);
        }
        if self.segments >= self.maximum_segments {
            return Err(RyanStreamFailure::SegmentLimit);
        }
        let deadline = Instant::now()
            .checked_add(self.timeout)
            .ok_or(RyanStreamFailure::InvalidLimits)?;
        if cancelled() {
            return Err(RyanStreamFailure::Cancelled);
        }
        let synthesizing = match &mut self.frontend {
            SpeechFrontend::Funded(worker) => {
                worker.begin_encode(&segment.text)?;
                false
            }
            SpeechFrontend::Reference(frontend) => {
                let mut tokens = [0; TOKEN_LIMIT];
                let length = frontend.encode(&segment.text, &mut tokens)?;
                self.worker.begin(&tokens[..length])?;
                true
            }
        };
        Ok(PendingSynthesis {
            deadline,
            identity,
            synthesizing,
        })
    }

    fn poll_segment(
        &mut self,
        work: &mut PendingSynthesis,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<bool, RyanStreamFailure> {
        if cancelled() {
            return Err(RyanStreamFailure::Cancelled);
        }
        if Instant::now() >= work.deadline {
            return Err(RyanStreamFailure::TimedOut);
        }
        if !work.synthesizing {
            let SpeechFrontend::Funded(phonemizer) = &mut self.frontend else {
                return Err(RyanStreamFailure::InvalidInput);
            };
            let mut tokens = [0; TOKEN_LIMIT];
            if let Some(length) = phonemizer.poll_encode(&mut tokens)? {
                self.worker.begin(&tokens[..length])?;
                work.synthesizing = true;
            }
            return Ok(false);
        }
        match self
            .worker
            .poll_with_frame_limit(self.maximum_frames - self.frames)
        {
            Ok(false) => return Ok(false),
            Ok(true) => {}
            Err(NativeBackingRefusal::SpeechFrameLimit) => {
                return Err(RyanStreamFailure::FrameLimit);
            }
            Err(error) => return Err(error.into()),
        }
        self.frames += self.worker.pending_frames() as u64;
        self.segments += 1;
        self.identity = Some(work.identity);
        Ok(true)
    }
}

#[cfg(test)]
mod reply_proof;
