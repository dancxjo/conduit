//! Apply the checked Q8 gain expression to each channel of a finite PCM block.
use super::{single_program, DspSourcePackage, PreparedPortableExpressionEvaluator};
use crate::{AUDIO_RENDER_BLOCK_FRAMES, DSP_DEMAND_PCM_BYTES, DSP_GAIN_MAXIMUM_Q8};
use alloc::{format, string::String};
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, PCM_FRAME_HEADER_ENCODED_LEN,
};
use conduit_core::{
    kind_id, validate_canonical_structured_value, InfoBool, PreparedStructuredComposer,
    StructuredInfoType, StructuredInfoTypeShape, BOOL_INFO_ID,
};

const BLOCK_BYTES: usize = DSP_DEMAND_PCM_BYTES as usize;
const I32: &str = "value/i32";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DspGainBlockRefusal {
    InvalidPcm,
    Expression,
}

pub struct PreparedDspGainBlock {
    expression: PreparedPortableExpressionEvaluator,
    control: PreparedStructuredComposer,
    sample: PreparedStructuredComposer,
    gain: PreparedStructuredComposer,
    cancelled: PreparedStructuredComposer,
}

impl PreparedDspGainBlock {
    pub fn prepare(package: &DspSourcePackage, gain_q8: u64) -> Result<Self, String> {
        if gain_q8 > DSP_GAIN_MAXIMUM_Q8 {
            return Err("startup gain-q8 is outside 0..4096".into());
        }
        let source = package
            .exports
            .resolve("audio/dsp/gain-value")
            .ok_or("DSP package does not export its Value gain expression")?;
        let program = single_program(package, &source.name.text)?;
        let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
            return Err("gain expression input must be the checked gain record".into());
        };
        if !fields
            .iter()
            .map(|field| field.name())
            .eq(["cancelled", "gain_q8", "sample"])
        {
            return Err("gain expression input fields differ from its PCM adapter".into());
        }
        let mut gain = leaf_composer(I32)?;
        gain.leaf(&(gain_q8 as i32).to_le_bytes())
            .map_err(|error| format!("prepare fixed Q8 gain: {error:?}"))?;
        let mut cancelled = leaf_composer(BOOL_INFO_ID)?;
        cancelled
            .leaf(&InfoBool::new(false).encode())
            .map_err(|error| format!("prepare Q8 gain cancellation field: {error:?}"))?;
        let mut prepared = Self {
            expression: PreparedPortableExpressionEvaluator::new(&program)
                .map_err(|error| format!("prepare gain expression: {error:?}"))?,
            control: PreparedStructuredComposer::new(&program.input_type, 512)
                .map_err(|error| format!("prepare gain control: {error:?}"))?,
            sample: leaf_composer(I32)?,
            gain,
            cancelled,
        };
        prepared
            .sample(0)
            .map_err(|error| format!("verify gain input and output Types: {error:?}"))?;
        Ok(prepared)
    }

    /// Check the original geometry before copying its exact header. All
    /// evaluation and PCM storage have already been allocated at preparation.
    pub fn apply(
        &mut self,
        source: &[u8],
        output: &mut [u8; BLOCK_BYTES],
    ) -> Result<(), DspGainBlockRefusal> {
        let (header, payload) =
            PcmFrameHeader::decode_frame(source).map_err(|_| DspGainBlockRefusal::InvalidPcm)?;
        if source.len() != BLOCK_BYTES
            || header.sample_rate_hz() != 48_000
            || header.layout() != PcmChannelLayout::StereoLeftRight
            || header.representation() != PcmSampleRepresentation::Signed16LittleEndian
            || header.frame_count() != AUDIO_RENDER_BLOCK_FRAMES
        {
            return Err(DspGainBlockRefusal::InvalidPcm);
        }
        let (output_header, output_payload) = output.split_at_mut(PCM_FRAME_HEADER_ENCODED_LEN);
        output_header.copy_from_slice(&source[..PCM_FRAME_HEADER_ENCODED_LEN]);
        for (input, target) in payload
            .chunks_exact(2)
            .zip(output_payload.chunks_exact_mut(2))
        {
            let sample = i16::from_le_bytes([input[0], input[1]]);
            target.copy_from_slice(&self.sample(sample)?.to_le_bytes());
        }
        Ok(())
    }

    fn sample(&mut self, sample: i16) -> Result<i16, DspGainBlockRefusal> {
        let invalid = |_| DspGainBlockRefusal::Expression;
        let sample = self
            .sample
            .leaf(&i32::from(sample).to_le_bytes())
            .map_err(invalid)?;
        let control = self
            .control
            .record(&[
                validate_canonical_structured_value(self.cancelled.encoded()).map_err(invalid)?,
                validate_canonical_structured_value(self.gain.encoded()).map_err(invalid)?,
                validate_canonical_structured_value(sample).map_err(invalid)?,
            ])
            .map_err(invalid)?;
        let evaluated = self
            .expression
            .evaluate(control)
            .map_err(|_| DspGainBlockRefusal::Expression)?;
        let result = validate_canonical_structured_value(evaluated)
            .map_err(invalid)?
            .variant_payload("sample")
            .map_err(invalid)?
            .ok_or(DspGainBlockRefusal::Expression)?
            .primitive_representation_bytes(I32)
            .map_err(invalid)?;
        let raw = i32::from_le_bytes(
            result
                .try_into()
                .map_err(|_| DspGainBlockRefusal::Expression)?,
        );
        i16::try_from(raw).map_err(|_| DspGainBlockRefusal::Expression)
    }
}

fn leaf_composer(identity: &str) -> Result<PreparedStructuredComposer, String> {
    let ty = StructuredInfoType::leaf(kind_id(identity))
        .map_err(|error| format!("prepare Q8 gain leaf Type: {error:?}"))?;
    PreparedStructuredComposer::new(&ty, 64)
        .map_err(|error| format!("prepare Q8 gain leaf composer: {error:?}"))
}
