//! One ordered utterance, fixed PCM storage, demand-driven real synthesis.
use super::ryan_worker::{RyanWorker, SCRIPT as RYAN_WORKER_SCRIPT};
use super::*;
use crate::hosted_process::stream::{ProcessStream, StreamFailure};
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmReplyEvent, PcmSampleRepresentation};
use conduit_tongues::CommittedReplySpeech;
use std::task::Poll;

#[derive(Clone, Copy)]
pub(crate) struct StreamLimits {
    pub maximum_bytes: u32,
    pub maximum_millis: u32,
    pub maximum_segments: u32,
    pub maximum_replies: u32,
}
impl StreamLimits {
    pub fn from_placement(placement: &PlannedGear) -> Result<Self, EspeakFailure> {
        let replies =
            placement.kind_id.as_str() == conduit_tongues::SPEECH_SYNTHESIZE_REPLY_EVENTS_KIND;
        if placement.configuration.len() != 4 + usize::from(replies) {
            return Err(EspeakFailure::InvalidLimits);
        }
        let value = |key: &str, maximum: u32| {
            let values: Vec<_> = placement
                .configuration
                .iter()
                .filter(|v| v.key == key)
                .collect();
            match values.as_slice() {
                [entry] => match entry.value {
                    ConfigurationValue::U64(value) if value > 0 && value <= u64::from(maximum) => {
                        Ok(value as u32)
                    }
                    _ => Err(EspeakFailure::InvalidLimits),
                },
                _ => Err(EspeakFailure::InvalidLimits),
            }
        };
        Ok(Self {
            maximum_bytes: value(
                "maximum-output-bytes",
                conduit_tongues::MAXIMUM_STREAM_PCM_BYTES,
            )?,
            maximum_millis: value(
                "maximum-audio-millis",
                conduit_tongues::MAXIMUM_STREAM_AUDIO_MILLIS,
            )?,
            maximum_replies: if replies {
                value(
                    "maximum-replies",
                    conduit_tongues::MAXIMUM_SPEECH_REPLIES_PER_PLAY,
                )?
            } else {
                0
            },
            maximum_segments: value(
                "maximum-segments",
                conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS as u32,
            )?,
        })
    }
}
pub(crate) struct StreamingSpeech {
    limits: StreamLimits,
    process: Option<ProcessStream>,
    ryan: Option<RyanWorker>,
    warming_ryan: bool,
    identity: Option<String>,
    next_sequence: u32,
    frames: u64,
    segments: u32,
    reply: u64,
    reply_first_frame: u64,
    reply_boundary: ReplyBoundary,
    segment_boundary_sent: bool,
    reply_block: [u8; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize],
    clock: u64,
    segment_bytes: usize,
    ryan_ended: bool,
    header: [u8; 44],
    header_read: usize,
    payload: [u8; conduit_std_offers::RYAN_REPLY_FRAMES_PER_BLOCK as usize * 2],
    payload_read: usize,
    block: Vec<u8>,
    text_hash: Sha256,
    pcm_hash: Sha256,
}
#[derive(Clone, Copy)]
enum ReplyBoundary {
    None,
    Emit(u64),
    Acknowledge,
    Acknowledged,
}

impl StreamingSpeech {
    pub(crate) fn admitted_backing_bytes(adapter: &EspeakSpeechAdapter) -> Result<usize, String> {
        let worker_script_bytes = if adapter.is_ryan() {
            RYAN_WORKER_SCRIPT.len() + 16
        } else {
            0
        };
        let command = crate::hosted_process::layout::process_layout(
            adapter.discovery.executable.as_os_str().len(),
            adapter
                .arguments
                .iter()
                .map(|argument| argument.len())
                .chain([worker_script_bytes]),
            0,
            4096,
        )?;
        let environment_bytes = adapter
            .environment
            .iter()
            .try_fold(0_usize, |total, (name, value)| {
                total.checked_add(
                    3 * (name.len() + value.len() + 2) + 2 * core::mem::size_of::<usize>(),
                )
            })
            .ok_or("speech environment backing overflow")?;
        adapter
            .discovery
            .verification_backing_bytes()
            .and_then(|bytes| bytes.checked_add(command.preparation_bytes))
            .and_then(|bytes| bytes.checked_add(command.spawn_bytes))
            .and_then(|bytes| bytes.checked_add(environment_bytes))
            .and_then(|bytes| {
                bytes.checked_add(2 * conduit_tongues::MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES)
            })
            .and_then(|bytes| {
                bytes
                    .checked_add(conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize)
                    .and_then(|bytes| bytes.checked_add(core::mem::size_of::<Self>()))
            })
            .ok_or_else(|| "speech stream preparation backing overflow".into())
    }

    pub fn prepare(
        adapter: &EspeakSpeechAdapter,
        placement: &PlannedGear,
    ) -> Result<Self, EspeakFailure> {
        adapter.validate_placement(placement)?;
        Ok(Self::with_limits(StreamLimits::from_placement(placement)?))
    }

    fn with_limits(limits: StreamLimits) -> Self {
        Self {
            limits,
            process: None,
            ryan: None,
            warming_ryan: false,
            identity: None,
            next_sequence: 0,
            frames: 0,
            segments: 0,
            reply: 0,
            reply_first_frame: 0,
            reply_boundary: ReplyBoundary::None,
            segment_boundary_sent: false,
            reply_block: [0; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize],
            clock: 0,
            segment_bytes: 0,
            ryan_ended: false,
            header: [0; 44],
            header_read: 0,
            payload: [0; conduit_std_offers::RYAN_REPLY_FRAMES_PER_BLOCK as usize * 2],
            payload_read: 0,
            block: Vec::with_capacity(conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize),
            text_hash: Sha256::new(),
            pcm_hash: Sha256::new(),
        }
    }
    pub(crate) fn retire(&mut self) {
        self.process.take();
        self.ryan.take();
        self.warming_ryan = false;
        self.ryan_ended = false;
    }

    pub(crate) fn ryan_is_ready(&self) -> bool {
        self.ryan.as_ref().is_some_and(RyanWorker::is_ready) && !self.warming_ryan
    }

    pub fn next(
        &mut self,
        adapter: &EspeakSpeechAdapter,
        input: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<&[u8]>, EspeakFailure> {
        self.begin_pull(adapter, input, &cancelled)?;
        loop {
            match self.poll_block(adapter, &cancelled)? {
                Poll::Ready(length) => return Ok(length.map(|len| self.output(len))),
                Poll::Pending => std::thread::sleep(crate::hosted_process::POLL),
            }
        }
    }

    /// Bind a new Host Call once. Polling that call never resubmits its text.
    pub(crate) fn begin_pull(
        &mut self,
        adapter: &EspeakSpeechAdapter,
        input: &[u8],
        cancelled: impl Fn() -> bool,
    ) -> Result<(), EspeakFailure> {
        if cancelled() {
            self.retire();
            return Err(EspeakFailure::Cancelled);
        }
        if self.process.is_some()
            || self.ryan.as_ref().is_some_and(RyanWorker::active)
            || self.ryan_ended
            || self.segment_boundary_sent
        {
            return if input == [0] {
                Ok(())
            } else {
                Err(EspeakFailure::InvalidText)
            };
        }
        if input == [0]
            && self.limits.maximum_replies != 0
            && self.segments == 0
            && self.reply == 0
            && self.ryan.is_none()
        {
            adapter.discovery.verify()?;
            if cancelled() {
                return Err(EspeakFailure::Cancelled);
            }
            self.ryan = Some(RyanWorker::start(adapter)?);
            self.warming_ryan = true;
            return Ok(());
        }
        let segment = if self.limits.maximum_replies == 0 {
            conduit_tongues::decode_speakable_segment(input)
                .map_err(|_| EspeakFailure::InvalidText)?
        } else {
            if matches!(self.reply_boundary, ReplyBoundary::Acknowledge) && input == [0] {
                self.reply_boundary = ReplyBoundary::Acknowledged;
                return Ok(());
            }
            if !matches!(self.reply_boundary, ReplyBoundary::None)
                || self.reply >= u64::from(self.limits.maximum_replies)
            {
                return Err(EspeakFailure::InvalidText);
            }
            match CommittedReplySpeech::decode(input).map_err(|_| EspeakFailure::InvalidText)? {
                CommittedReplySpeech::Segment { reply, segment } if reply == self.reply => segment,
                CommittedReplySpeech::Completed { reply } if reply == self.reply => {
                    self.reply_boundary = ReplyBoundary::Emit(reply);
                    self.reply += 1;
                    self.reply_first_frame = self.frames;
                    self.next_sequence = 0;
                    self.identity = None;
                    return Ok(());
                }
                _ => return Err(EspeakFailure::InvalidText),
            }
        };
        if segment.sequence != self.next_sequence
            || self.segments >= self.limits.maximum_segments
            || self
                .identity
                .as_ref()
                .is_some_and(|id| id != &segment.stream_identity)
            || segment.text.contains('\0')
        {
            return Err(EspeakFailure::InvalidText);
        }
        adapter.discovery.verify()?;
        if cancelled() {
            return Err(EspeakFailure::Cancelled);
        }
        let remaining = self.limits.maximum_bytes as usize - self.frames as usize * 2;
        if adapter.is_ryan() && self.limits.maximum_replies != 0 {
            if self.ryan.is_none() {
                self.ryan = Some(RyanWorker::start(adapter)?);
            }
            self.ryan
                .as_mut()
                .expect("retained Ryan worker")
                .begin(&segment.text)?;
        } else {
            self.process = Some(
                ProcessStream::start(&ProcessRequest {
                    program: &adapter.discovery.executable,
                    arguments: &adapter.arguments,
                    environment: &adapter.environment,
                    stdin: segment.text.as_bytes(),
                    maximum_stdout_bytes: remaining + 44,
                    maximum_stderr_bytes: 4096,
                    timeout: adapter.timeout,
                    require_process_group: true,
                })
                .map_err(|_| EspeakFailure::SpawnFailed)?,
            );
        }
        self.header_read = if adapter.is_ryan() {
            self.header.len()
        } else {
            0
        };
        self.payload_read = 0;
        if self.identity.is_none() {
            let digest = Sha256::digest(segment.stream_identity.as_bytes());
            self.clock = u64::from_le_bytes(digest[..8].try_into().expect("clock digest"));
        }
        self.identity.get_or_insert(segment.stream_identity);
        self.next_sequence += 1;
        self.segments += 1;
        self.text_hash
            .update((segment.text.len() as u32).to_le_bytes());
        self.text_hash.update(segment.text.as_bytes());
        self.segment_bytes = 0;
        Ok(())
    }

    pub(crate) fn poll_pcm(
        &mut self,
        adapter: &EspeakSpeechAdapter,
        cancelled: impl Fn() -> bool,
    ) -> Result<Poll<Option<&[u8]>>, EspeakFailure> {
        let next = self.poll_block(adapter, &cancelled)?;
        Ok(next.map(|length| length.map(|len| self.output(len))))
    }

    fn output(&self, len: usize) -> &[u8] {
        if self.limits.maximum_replies == 0 {
            &self.block[..len]
        } else {
            &self.reply_block[..len]
        }
    }

    fn poll_block(
        &mut self,
        adapter: &EspeakSpeechAdapter,
        cancelled: impl Fn() -> bool,
    ) -> Result<Poll<Option<usize>>, EspeakFailure> {
        if cancelled() {
            self.retire();
            return Err(EspeakFailure::Cancelled);
        }
        if self.warming_ryan {
            if !self
                .ryan
                .as_mut()
                .expect("warming Ryan worker")
                .poll_ready(cancelled)?
            {
                return Ok(Poll::Pending);
            }
            self.warming_ryan = false;
            return Ok(Poll::Ready(None));
        }
        if self.segment_boundary_sent {
            self.segment_boundary_sent = false;
            return Ok(Poll::Ready(None));
        }
        let event = match self.reply_boundary {
            ReplyBoundary::Emit(reply) => {
                self.reply_boundary = ReplyBoundary::Acknowledge;
                PcmReplyEvent::Completed { reply }
            }
            ReplyBoundary::Acknowledged => {
                self.reply_boundary = ReplyBoundary::None;
                return Ok(Poll::Ready(None));
            }
            ReplyBoundary::Acknowledge => return Err(EspeakFailure::InvalidText),
            ReplyBoundary::None => match self.poll_ready(adapter, cancelled)? {
                Poll::Pending => return Ok(Poll::Pending),
                Poll::Ready(false) if self.limits.maximum_replies == 0 => {
                    return Ok(Poll::Ready(None));
                }
                Poll::Ready(false) => {
                    let segment = self
                        .next_sequence
                        .checked_sub(1)
                        .ok_or(EspeakFailure::InvalidText)?;
                    self.segment_boundary_sent = true;
                    PcmReplyEvent::SegmentCompleted {
                        reply: self.reply,
                        segment: u64::from(segment),
                    }
                }
                Poll::Ready(true) if self.limits.maximum_replies == 0 => {
                    return Ok(Poll::Ready(Some(self.block.len())));
                }
                Poll::Ready(true) => PcmReplyEvent::Frame {
                    reply: self.reply,
                    encoded: &self.block,
                },
            },
        };
        let len = event
            .encode_into(&mut self.reply_block)
            .map_err(|_| EspeakFailure::InvalidWav)?;
        Ok(Poll::Ready(Some(len)))
    }

    fn poll_ready(
        &mut self,
        adapter: &EspeakSpeechAdapter,
        cancelled: impl Fn() -> bool,
    ) -> Result<Poll<bool>, EspeakFailure> {
        if self.header_read < self.header.len() {
            let process = self.process.as_mut().ok_or(EspeakFailure::InvalidText)?;
            match process
                .poll_read(&mut self.header[self.header_read..], &cancelled)
                .map_err(terminal)?
            {
                None => return Ok(Poll::Pending),
                Some(0) => return Err(EspeakFailure::InvalidWav),
                Some(count) => self.header_read += count,
            }
            if self.header_read < self.header.len() {
                return Ok(Poll::Pending);
            }
            // Validate the fixed PCM format independently of streaming extent.
            let mut validation = [0; 46];
            validation[..44].copy_from_slice(&self.header);
            validation[4..8].copy_from_slice(&38_u32.to_le_bytes());
            validation[40..44].copy_from_slice(&2_u32.to_le_bytes());
            wav::pcm(&validation, 2)?;
        }
        let limit = if self.limits.maximum_replies == 0 {
            usize::from(conduit_std_offers::SPEECH_FRAMES_PER_BLOCK) * 2
        } else {
            self.payload.len()
        };
        let read = if self.ryan_ended {
            Some(0)
        } else if let Some(worker) = self.ryan.as_mut() {
            worker.poll_read(&mut self.payload[self.payload_read..limit], &cancelled)?
        } else {
            self.process
                .as_mut()
                .ok_or(EspeakFailure::InvalidText)?
                .poll_read(&mut self.payload[self.payload_read..limit], &cancelled)
                .map_err(terminal)?
        };
        let eof = match read {
            None => return Ok(Poll::Pending),
            Some(0) => true,
            Some(count) => {
                self.payload_read += count;
                if self.payload_read < limit {
                    return Ok(Poll::Pending);
                }
                false
            }
        };
        let count = self.payload_read;
        self.payload_read = 0;
        if !count.is_multiple_of(2) {
            return Err(EspeakFailure::InvalidWav);
        }
        self.segment_bytes += count;
        if eof {
            self.ryan_ended = self.ryan.is_some();
            let riff = u32::from_le_bytes(self.header[4..8].try_into().unwrap());
            let data = u32::from_le_bytes(self.header[40..44].try_into().unwrap());
            if self.segment_bytes == 0
                || (!adapter.is_ryan()
                    && !((riff == 0x7ffff024 && data == 0x7ffff000)
                        || (data as usize == self.segment_bytes
                            && riff as usize == self.segment_bytes + 36)))
            {
                return Err(EspeakFailure::InvalidWav);
            }
            // Keep the completed handle until the caller pulls the segment terminal.
            if count == 0 {
                adapter.discovery.verify()?;
                if cancelled() {
                    self.retire();
                    return Err(EspeakFailure::Cancelled);
                }
                self.process.take();
                self.ryan_ended = false;
                return Ok(Poll::Ready(false));
            }
        }
        let next = self.frames + (count / 2) as u64;
        if next * 2 > u64::from(self.limits.maximum_bytes)
            || next * 1000 > u64::from(self.limits.maximum_millis) * 22_050
        {
            self.retire();
            return Err(EspeakFailure::OutputOverflow);
        }
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            22_050,
            PcmChannelLayout::Mono,
            (count / 2) as u16,
            self.clock,
            self.frames - self.reply_first_frame,
            false,
        )
        .map_err(|_| EspeakFailure::InvalidWav)?;
        self.frames = next;
        self.pcm_hash.update(&self.payload[..count]);
        self.block.clear();
        self.block.extend_from_slice(&header.encode());
        self.block.extend_from_slice(&self.payload[..count]);
        Ok(Poll::Ready(true))
    }
}
fn terminal(value: StreamFailure) -> EspeakFailure {
    match value {
        StreamFailure::StdoutBoundExceeded => EspeakFailure::OutputOverflow,
        StreamFailure::Terminal(ProcessTerminal::Cancelled) => EspeakFailure::Cancelled,
        StreamFailure::Terminal(ProcessTerminal::TimedOut) => EspeakFailure::Timeout,
        _ => EspeakFailure::ProviderLost,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn segment_marker_accepts_its_final_continuation_after_worker_eof() {
        let (_files, discovery) = super::super::tests::fixture();
        let adapter = super::super::tests::adapter(discovery);
        let mut stream = StreamingSpeech::with_limits(StreamLimits {
            maximum_bytes: 4096,
            maximum_millis: 1000,
            maximum_segments: 3,
            maximum_replies: 2,
        });
        stream.segments = 1;
        stream.segment_boundary_sent = true;

        assert_eq!(
            stream.begin_pull(&adapter, b"another segment", || false),
            Err(EspeakFailure::InvalidText)
        );
        assert_eq!(stream.begin_pull(&adapter, &[0], || false), Ok(()));
        assert_eq!(stream.poll_block(&adapter, || false), Ok(Poll::Ready(None)));
        assert!(!stream.segment_boundary_sent);
    }

    #[test]
    fn process_pcm_budget_failure_keeps_its_work_exhaustion_identity() {
        let pcm = terminal(StreamFailure::StdoutBoundExceeded);
        assert_eq!(pcm, EspeakFailure::OutputOverflow);
        assert_eq!(
            pcm.host_failure().1.code,
            conduit_kernel::FailureCode::WorkBudgetExhausted
        );
        let diagnostic = terminal(StreamFailure::Terminal(ProcessTerminal::ProviderLost(
            "stderr bound exceeded".into(),
        )));
        assert_eq!(diagnostic, EspeakFailure::ProviderLost);
        assert_eq!(
            diagnostic.host_failure().1.code,
            conduit_kernel::FailureCode::HostCallFailed
        );
    }

    #[test]
    fn stream_contract_admits_explicit_total_work_without_changing_single_shot() {
        let single = conduit_tongues::synthesize_semantic_contract();
        let stream = conduit_tongues::streaming_synthesize_semantic_contract();
        assert_eq!(
            single.kind_contract_revision.as_str(),
            "conduit.speech/synthesize@2"
        );
        assert_eq!(single.configuration.len(), 2);
        assert_eq!(
            stream.kind_contract_revision.as_str(),
            "conduit.speech/synthesize-stream@3"
        );
        assert_eq!(stream.configuration.len(), 4);
        assert_eq!(
            stream.configuration[0].default_value,
            ConfigurationValue::U64(131_072)
        );
        assert_eq!(
            single.configuration[0].rule,
            conduit_core::KindConfigurationRule::U64Range {
                minimum: 1,
                maximum: 131_072
            }
        );
        assert_eq!(
            stream.configuration[0].rule,
            conduit_core::KindConfigurationRule::U64Range {
                minimum: 1,
                maximum: 1_323_000
            }
        );
    }
}
