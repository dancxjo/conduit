//! Host-side handoff from a bounded native mono F32 reply to PCM Flow.

use super::{tensor_wire::TensorExchange, NativeBackingRefusal as Refusal};
use conduit_audio::PcmFrameHeader;
use conduit_tongues::{PreparedWaveformPcm, WaveformPcmRefusal};
use std::io::{Read, Write};

enum Phase {
    Idle,
    Receiving(u32),
    Acknowledging(u32),
    Draining,
    Retired,
}

pub struct NativeSpeechPcm {
    exchange: TensorExchange,
    pcm: PreparedWaveformPcm,
    phase: Phase,
}

impl NativeSpeechPcm {
    pub fn prepare(
        request_bytes: usize,
        rate: u32,
        clock: u64,
        block_frames: u16,
        pcm_bytes: u32,
    ) -> Result<Self, Refusal> {
        let pcm = PreparedWaveformPcm::prepare(rate, clock, block_frames, pcm_bytes)
            .map_err(pcm_refusal)?;
        Self::with_pcm(request_bytes, pcm_bytes, pcm)
    }

    pub(super) fn prepare_stream(
        request_bytes: usize,
        rate: u32,
        clock: u64,
        block_frames: u16,
        waveform_bytes: u32,
        origin_frame: u64,
    ) -> Result<Self, Refusal> {
        let pcm = PreparedWaveformPcm::prepare_stream_at(
            rate,
            clock,
            block_frames,
            waveform_bytes,
            conduit_tongues::MAXIMUM_STREAM_PCM_BYTES,
            origin_frame,
        )
        .map_err(pcm_refusal)?;
        Self::with_pcm(request_bytes, waveform_bytes, pcm)
    }

    /// Exact heap backing of one waveform plus request and reply slabs.
    pub(super) fn stream_backing_bytes(
        request_bytes: usize,
        waveform_bytes: u32,
    ) -> Result<usize, Refusal> {
        let waveform_bytes = waveform_bytes as usize;
        TensorExchange::fixed_backing_bytes(request_bytes, Self::reply_bytes(waveform_bytes)?)?
            .checked_add(waveform_bytes)
            .ok_or(Refusal::Capacity)
    }

    fn reply_bytes(waveform_bytes: usize) -> Result<usize, Refusal> {
        waveform_bytes
            .checked_mul(2)
            .and_then(|bytes| bytes.checked_add(4))
            .ok_or(Refusal::Capacity)
    }

    fn with_pcm(
        request_bytes: usize,
        pcm_bytes: u32,
        pcm: PreparedWaveformPcm,
    ) -> Result<Self, Refusal> {
        let exchange =
            TensorExchange::prepare(request_bytes, Self::reply_bytes(pcm_bytes as usize)?)?;
        Ok(Self {
            exchange,
            pcm,
            phase: Phase::Idle,
        })
    }

    pub(super) fn select_reply_block_frames(&mut self) -> Result<(), Refusal> {
        if !matches!(self.phase, Phase::Idle) {
            return Err(Refusal::Protocol);
        }
        self.pcm
            .select_block_frames(conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_SOURCE_FRAMES)
            .map_err(pcm_refusal)
    }

    pub(super) fn begin_reply(&mut self, maximum_reply_bytes: u32) -> Result<(), Refusal> {
        if !matches!(self.phase, Phase::Idle) {
            return Err(Refusal::Protocol);
        }
        self.pcm
            .begin_reply(maximum_reply_bytes)
            .map_err(pcm_refusal)
    }

    pub fn begin(&mut self, sequence: u32, payload: &[u8]) -> Result<(), Refusal> {
        if !matches!(self.phase, Phase::Idle) {
            return Err(Refusal::Protocol);
        }
        self.exchange.begin(sequence, payload)?;
        self.phase = Phase::Receiving(sequence);
        Ok(())
    }

    /// Advance at most one nonblocking transport operation. Audio becomes
    /// readable only after the worker receives the ACK byte.
    pub fn poll(
        &mut self,
        request: &mut impl Write,
        reply: &mut impl Read,
    ) -> Result<bool, Refusal> {
        self.poll_with_frame_limit(request, reply, u64::MAX)
    }

    pub(super) fn poll_with_frame_limit(
        &mut self,
        request: &mut impl Write,
        reply: &mut impl Read,
        remaining_frames: u64,
    ) -> Result<bool, Refusal> {
        let result = self.advance(request, reply, remaining_frames);
        if result.is_err() {
            self.retire();
        }
        result
    }

    fn advance(
        &mut self,
        request: &mut impl Write,
        reply: &mut impl Read,
        remaining_frames: u64,
    ) -> Result<bool, Refusal> {
        match self.phase {
            Phase::Receiving(sequence) => {
                if self.exchange.poll(request, reply)? {
                    let payload = self.exchange.staged().ok_or(Refusal::Protocol)?;
                    let (frames, samples) = payload
                        .split_first_chunk::<4>()
                        .ok_or(Refusal::InvalidOutput)?;
                    let frames = u32::from_le_bytes(*frames);
                    if frames == 0 || u64::from(frames) * 4 != samples.len() as u64 {
                        return Err(Refusal::InvalidOutput);
                    }
                    if u64::from(frames) > remaining_frames {
                        return Err(Refusal::SpeechFrameLimit);
                    }
                    self.pcm.stage(frames, samples).map_err(pcm_refusal)?;
                    self.phase = Phase::Acknowledging(sequence);
                }
                Ok(false)
            }
            Phase::Acknowledging(sequence) => {
                if !self.exchange.acknowledge(sequence, request)? {
                    return Ok(false);
                }
                self.pcm.commit().map_err(pcm_refusal)?;
                self.phase = Phase::Draining;
                Ok(true)
            }
            Phase::Draining => Ok(true),
            Phase::Idle | Phase::Retired => Err(Refusal::Protocol),
        }
    }

    pub(super) fn pending_frames(&self) -> usize {
        self.pcm.pending_frames()
    }

    pub fn write_next(&self, output: &mut [u8]) -> Result<Option<PcmFrameHeader>, Refusal> {
        self.pcm.write_next(output).map_err(pcm_refusal)
    }

    /// Call only after the planned output admits this exact block.
    pub fn acknowledge_block(&mut self, block: PcmFrameHeader) -> Result<(), Refusal> {
        self.pcm.acknowledge(block).map_err(pcm_refusal)?;
        if self.pcm.is_idle() {
            self.phase = Phase::Idle;
        }
        Ok(())
    }

    pub(super) fn drained_end_frame(&self) -> Result<u64, Refusal> {
        if !matches!(self.phase, Phase::Idle) {
            return Err(Refusal::Protocol);
        }
        Ok(self.pcm.committed_end_frame())
    }

    pub fn retire(&mut self) {
        self.exchange.retire();
        self.pcm.discard_phrase();
        self.phase = Phase::Retired;
    }
}

fn pcm_refusal(error: WaveformPcmRefusal) -> Refusal {
    match error {
        WaveformPcmRefusal::Capacity => Refusal::Capacity,
        WaveformPcmRefusal::InvalidWaveform => Refusal::InvalidOutput,
        WaveformPcmRefusal::InvalidProfile | WaveformPcmRefusal::Lifecycle => Refusal::Protocol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_model_backing::tensor_wire::write_tensor_payload;
    use conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN;
    use std::io::{self, Cursor};

    #[derive(Default)]
    struct Request {
        bytes: Vec<u8>,
        block_ack: bool,
    }

    impl Write for Request {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.block_ack && bytes == b"C" {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn reply(sample: f32) -> Cursor<Vec<u8>> {
        let mut payload = [0; 8];
        payload[..4].copy_from_slice(&1u32.to_le_bytes());
        payload[4..].copy_from_slice(&sample.to_le_bytes());
        let mut bytes = Vec::new();
        write_tensor_payload(&mut bytes, 1, &payload, payload.len()).unwrap();
        Cursor::new(bytes)
    }

    #[test]
    fn ack_pressure_and_output_pressure_hold_the_exact_phrase() {
        let mut speech = NativeSpeechPcm::prepare(8, 22_050, 1, 25, 8).unwrap();
        let mut request = Request {
            block_ack: true,
            ..Request::default()
        };
        let mut reply = reply(0.5);
        let mut output = [0; PCM_FRAME_HEADER_ENCODED_LEN + 2];
        speech.begin(1, b"tokens").unwrap();

        for _ in 0..5 {
            assert!(!speech.poll(&mut request, &mut reply).unwrap());
            assert!(speech.write_next(&mut output).unwrap().is_none());
        }
        request.block_ack = false;
        assert!(speech.poll(&mut request, &mut reply).unwrap());
        assert_eq!(request.bytes.last(), Some(&b'C'));

        let block = speech.write_next(&mut output).unwrap().unwrap();
        let bytes = output;
        assert_eq!(speech.write_next(&mut output).unwrap(), Some(block));
        assert_eq!(output, bytes);
        assert_eq!(
            &output[PCM_FRAME_HEADER_ENCODED_LEN..],
            &16383i16.to_le_bytes()
        );
        assert!(matches!(speech.begin(2, b"next"), Err(Refusal::Protocol)));
        speech.acknowledge_block(block).unwrap();
        assert!(speech.write_next(&mut output).unwrap().is_none());
        speech.begin(2, b"next").unwrap();
    }

    #[test]
    fn waveform_beyond_remaining_frames_is_rejected_before_ack() {
        let mut speech = NativeSpeechPcm::prepare(8, 22_050, 1, 25, 8).unwrap();
        let mut request = Request::default();
        let mut reply = reply(0.5);
        speech.begin(1, b"tokens").unwrap();
        for _ in 0..2 {
            assert!(!speech
                .poll_with_frame_limit(&mut request, &mut reply, 0)
                .unwrap());
        }
        assert_eq!(
            speech.poll_with_frame_limit(&mut request, &mut reply, 0),
            Err(Refusal::SpeechFrameLimit)
        );
        assert_eq!(request.bytes.len(), 8 + b"tokens".len());
        assert!(speech.write_next(&mut []).unwrap().is_none());
    }

    #[test]
    fn invalid_reply_never_sends_ack_or_publishes_pcm() {
        let mut speech = NativeSpeechPcm::prepare(8, 22_050, 1, 25, 8).unwrap();
        let mut request = Request::default();
        let mut reply = reply(f32::NAN);
        speech.begin(1, b"tokens").unwrap();
        for _ in 0..2 {
            assert!(!speech.poll(&mut request, &mut reply).unwrap());
        }
        assert!(matches!(
            speech.poll(&mut request, &mut reply),
            Err(Refusal::InvalidOutput)
        ));
        assert_eq!(request.bytes.len(), 8 + b"tokens".len());
        assert!(speech.write_next(&mut []).unwrap().is_none());
        assert!(matches!(speech.begin(2, b"next"), Err(Refusal::Protocol)));
    }
}
